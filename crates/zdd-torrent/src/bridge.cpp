#include "bridge.h"

#include <chrono>
#include <stdexcept>
#include <string_view>

#include <libtorrent/add_torrent_params.hpp>
#include <libtorrent/alert_types.hpp>
#include <libtorrent/announce_entry.hpp>
#include <libtorrent/file_storage.hpp>
#include <libtorrent/hex.hpp>
#include <libtorrent/ip_filter.hpp>
#include <libtorrent/load_torrent.hpp>
#include <libtorrent/magnet_uri.hpp>
#include <libtorrent/peer_info.hpp>
#include <libtorrent/read_resume_data.hpp>
#include <libtorrent/session_params.hpp>
#include <libtorrent/settings_pack.hpp>
#include <libtorrent/torrent_info.hpp>
#include <libtorrent/torrent_status.hpp>
#include <libtorrent/write_resume_data.hpp>

#include "zdd-torrent/src/ffi.rs.h"

namespace zdd {
namespace {

enum class Kind : std::uint8_t { metadata = 1, finished = 2, error = 3, saved = 4, removed = 5, unsaved = 6 };

rust::String text(std::string const &value) { return rust::String::lossy(value); }

std::string plain(rust::Str value) { return std::string(value.data(), value.size()); }

lt::span<char const> bytes(rust::Slice<std::uint8_t const> data) {
  return {reinterpret_cast<char const *>(data.data()), static_cast<std::ptrdiff_t>(data.size())};
}

rust::Vec<std::uint8_t> give(std::vector<char> const &data) {
  rust::Vec<std::uint8_t> out;
  out.reserve(data.size());
  for (char const byte : data) out.push_back(static_cast<std::uint8_t>(byte));
  return out;
}

constexpr int tries_per_peer = 3;
constexpr std::string_view leftover = ".unfinished";

bool is_leftover(std::string_view path) {
  return path.size() > leftover.size() && path.substr(path.size() - leftover.size()) == leftover;
}

std::string name_of(lt::info_hash_t const &hashes) {
  auto const best = hashes.get_best();
  return lt::aux::to_hex(lt::span<char const>(best.data(), best.size()));
}

void check(lt::error_code const &error) {
  if (error) throw std::runtime_error(error.message());
}

lt::settings_pack pack(Tuning const &tuning) {
  using sp = lt::settings_pack;
  sp out;
  out.set_str(sp::user_agent, std::string(tuning.agent));
  out.set_str(sp::listen_interfaces, std::string(tuning.listen));
  out.set_str(sp::outgoing_interfaces, std::string(tuning.outgoing));
  out.set_int(sp::download_rate_limit, tuning.download_limit);
  out.set_int(sp::upload_rate_limit, tuning.upload_limit);
  out.set_int(sp::connections_limit, tuning.connections);
  out.set_bool(sp::enable_dht, tuning.dht);
  out.set_bool(sp::enable_lsd, tuning.local_peers);
  out.set_bool(sp::enable_upnp, tuning.port_mapping);
  out.set_bool(sp::enable_natpmp, tuning.port_mapping);
  out.set_bool(sp::enable_incoming_utp, tuning.utp);
  out.set_bool(sp::enable_outgoing_utp, tuning.utp);
  out.set_int(sp::active_downloads, -1);
  out.set_int(sp::active_seeds, -1);
  out.set_int(sp::active_limit, -1);
  out.set_int(sp::alert_queue_size, 20000);
  out.set_int(sp::min_reconnect_time, 10);
  out.set_int(sp::max_failcount, tries_per_peer);
  out.set_bool(sp::validate_https_trackers, true);
  int const policy = tuning.encryption == 2 ? sp::pe_forced : tuning.encryption == 1 ? sp::pe_enabled : sp::pe_disabled;
  out.set_int(sp::in_enc_policy, policy);
  out.set_int(sp::out_enc_policy, policy);
  out.set_bool(sp::prefer_rc4, tuning.encryption == 2);
  bool const login = !tuning.proxy_user.empty();
  int const kind = tuning.proxy_kind == 1   ? (login ? sp::http_pw : sp::http)
                   : tuning.proxy_kind == 2 ? (login ? sp::socks5_pw : sp::socks5)
                                            : sp::none;
  out.set_int(sp::proxy_type, kind);
  out.set_str(sp::proxy_hostname, std::string(tuning.proxy_host));
  out.set_int(sp::proxy_port, tuning.proxy_port);
  out.set_str(sp::proxy_username, std::string(tuning.proxy_user));
  out.set_str(sp::proxy_password, std::string(tuning.proxy_password));
  out.set_bool(sp::proxy_hostnames, kind != sp::none);
  out.set_bool(sp::proxy_peer_connections, kind != sp::none);
  out.set_bool(sp::proxy_tracker_connections, kind != sp::none);
  out.set_int(sp::alert_mask, static_cast<int>(static_cast<std::uint32_t>(
                                  lt::alert_category::status | lt::alert_category::error | lt::alert_category::storage)));
  return out;
}

lt::load_torrent_limits limits() {
  lt::load_torrent_limits out;
  out.max_buffer_size = 32 * 1024 * 1024;
  out.max_pieces = 0x200000;
  return out;
}

Preview preview(lt::add_torrent_params const &params) {
  Preview out;
  out.hash = text(name_of(params.ti ? params.ti->info_hashes() : params.info_hashes));
  out.name = text(params.ti ? params.ti->name() : params.name);
  out.total = 0;
  out.is_private = false;
  if (params.ti) {
    out.is_private = params.ti->priv();
    auto const &files = params.ti->layout();
    for (auto const index : files.file_range()) {
      if (files.pad_file_at(index)) continue;
      out.total += files.file_size(index);
      out.files.push_back(FileRow{text(files.file_path(index)), files.file_size(index), 0, 4});
    }
  }
  return out;
}

void arrange(lt::add_torrent_params &params, rust::Slice<std::uint8_t const> priorities, rust::Str root) {
  auto const &files = params.ti->layout();
  std::size_t next = 0;
  if (!priorities.empty()) params.file_priorities.clear();
  for (auto const index : files.file_range()) {
    bool const pad = files.pad_file_at(index);
    if (!priorities.empty()) {
      std::uint8_t const wanted = pad || next >= priorities.size() ? std::uint8_t(0) : priorities[next];
      params.file_priorities.push_back(lt::download_priority_t(wanted));
    }
    if (!pad) ++next;
    if (!root.empty() && !pad) {
      auto const path = files.file_path(index);
      auto const cut = path.find_first_of("/\\");
      params.renamed_files[index] = plain(root) + (cut == std::string::npos ? std::string() : path.substr(cut));
    }
  }
}

}

Session::Session(lt::session_params params) : session_(std::move(params)) {}

std::unique_ptr<Session> open_session(rust::Slice<std::uint8_t const> state, Tuning const &tuning) {
  lt::session_params params;
  if (!state.empty()) params = lt::read_session_params(bytes(state), lt::session_handle::save_dht_state);
  params.settings = pack(tuning);
  auto session = std::make_unique<Session>(std::move(params));
  session->treat_everyone_alike();
  return session;
}

Preview inspect(rust::Slice<std::uint8_t const> torrent) { return preview(lt::load_torrent_buffer(bytes(torrent), limits())); }

Preview magnet_hash(rust::Str uri) {
  lt::error_code error;
  auto const params = lt::parse_magnet_uri(plain(uri), error);
  check(error);
  return preview(params);
}

void Session::treat_everyone_alike() const {
  std::uint32_t const everyone = 1u << static_cast<std::uint32_t>(lt::session_handle::global_peer_class_id);
  lt::ip_filter filter;
  filter.add_rule(lt::make_address_v4("0.0.0.0"), lt::make_address_v4("255.255.255.255"), everyone);
  filter.add_rule(lt::make_address_v6("::"), lt::make_address_v6("ffff:ffff:ffff:ffff:ffff:ffff:ffff:ffff"), everyone);
  session_.set_peer_class_filter(filter);
}

void Session::begin(rust::Str hash, rust::Str folder, rust::Slice<std::uint8_t const> priorities, rust::Str root) const {
  auto const before = find(hash);
  auto const info = before.torrent_file();
  if (!info) throw std::runtime_error("the file list is not known yet");
  lt::add_torrent_params params;
  params.ti = std::make_shared<lt::torrent_info>(*info);
  params.info_hashes = info->info_hashes();
  params.save_path = plain(folder);
  for (auto const &entry : before.trackers()) {
    params.trackers.push_back(entry.url);
    params.tracker_tiers.push_back(entry.tier);
  }
  for (auto const &url : before.url_seeds()) params.url_seeds.push_back(url);
  std::vector<lt::peer_info> peers;
  before.get_peer_info(peers);
  for (auto const &peer : peers) params.peers.push_back(peer.remote_endpoint());
  arrange(params, priorities, root);
  params.flags &= ~(lt::torrent_flags::auto_managed | lt::torrent_flags::paused | lt::torrent_flags::duplicate_is_error);
  params.flags |= lt::torrent_flags::update_subscribe;
  session_.remove_torrent(before, lt::session_handle::delete_partfile);
  auto const handle = session_.add_torrent(std::move(params));
  std::lock_guard<std::mutex> lock(guard_);
  known_[plain(hash)] = handle;
}

lt::torrent_handle Session::find(rust::Str hash) const {
  std::lock_guard<std::mutex> lock(guard_);
  auto const found = known_.find(plain(hash));
  if (found == known_.end() || !found->second.is_valid()) throw std::runtime_error("this torrent is not loaded");
  return found->second;
}

void Session::tune(Tuning const &tuning) const { session_.apply_settings(pack(tuning)); }

rust::String Session::add(rust::Str uri, rust::Slice<std::uint8_t const> torrent, rust::Slice<std::uint8_t const> resume,
                          rust::Str folder, rust::Slice<std::uint8_t const> priorities, rust::Str root) const {
  lt::add_torrent_params params;
  if (!torrent.empty()) {
    params = lt::load_torrent_buffer(bytes(torrent), limits());
  } else {
    lt::error_code error;
    params = lt::parse_magnet_uri(plain(uri), error);
    check(error);
  }
  if (!resume.empty()) {
    lt::error_code error;
    auto saved = lt::read_resume_data(bytes(resume), error, limits());
    auto const same = [&] {
      auto const &old = saved.ti ? saved.ti->info_hashes() : saved.info_hashes;
      auto const &now = params.ti ? params.ti->info_hashes() : params.info_hashes;
      return old.get_best() == now.get_best();
    };
    if (!error && same()) {
      if (!saved.ti) saved.ti = params.ti;
      if (saved.trackers.empty()) saved.trackers = params.trackers;
      params = std::move(saved);
    }
  }
  params.save_path = plain(folder);
  if (params.ti) arrange(params, priorities, root);
  else if (resume.empty()) params.flags |= lt::torrent_flags::default_dont_download;
  params.flags &= ~(lt::torrent_flags::auto_managed | lt::torrent_flags::paused);
  params.flags |= lt::torrent_flags::update_subscribe;
  params.flags &= ~lt::torrent_flags::duplicate_is_error;
  auto const handle = session_.add_torrent(std::move(params));
  auto const name = name_of(handle.info_hashes());
  std::lock_guard<std::mutex> lock(guard_);
  known_[name] = handle;
  return text(name);
}

void Session::pause(rust::Str hash) const { find(hash).pause(lt::torrent_handle::graceful_pause); }

void Session::resume(rust::Str hash) const {
  auto const handle = find(hash);
  handle.clear_error();
  handle.resume();
}

void Session::remove(rust::Str hash, bool files) const {
  auto const handle = find(hash);
  session_.remove_torrent(handle, files ? lt::session_handle::delete_files : lt::session_handle::delete_partfile);
  std::lock_guard<std::mutex> lock(guard_);
  known_.erase(plain(hash));
}

void Session::recheck(rust::Str hash) const { find(hash).force_recheck(); }

void Session::announce(rust::Str hash) const {
  auto const handle = find(hash);
  handle.force_reannounce();
  handle.force_dht_announce();
}

void Session::limit(rust::Str hash, std::int32_t down, std::int32_t up) const {
  auto const handle = find(hash);
  handle.set_download_limit(down);
  handle.set_upload_limit(up);
}

void Session::sequential(rust::Str hash, bool on) const {
  auto const handle = find(hash);
  if (on) handle.set_flags(lt::torrent_flags::sequential_download);
  else handle.unset_flags(lt::torrent_flags::sequential_download);
}

void Session::count_seeds_again(lt::torrent_handle const &handle) const {
  for (int const tries : {tries_per_peer + 1, tries_per_peer}) {
    lt::settings_pack nudge;
    nudge.set_int(lt::settings_pack::max_failcount, tries);
    session_.apply_settings(std::move(nudge));
  }
  int const allowed = handle.max_connections();
  handle.set_max_connections(allowed - 1);
  handle.set_max_connections(allowed);
}

void Session::choose(rust::Str hash, rust::Slice<std::uint8_t const> priorities) const {
  auto const handle = find(hash);
  auto const info = handle.torrent_file();
  if (!info) throw std::runtime_error("the file list is not known yet");
  std::vector<lt::download_priority_t> wanted;
  std::size_t next = 0;
  auto const &files = info->layout();
  auto const done = handle.file_progress(lt::torrent_handle::piece_granularity);
  auto const renames = handle.get_renamed_files();
  lt::filenames const names(files, renames);
  for (auto const index : files.file_range()) {
    bool const pad = files.pad_file_at(index);
    wanted.push_back(lt::download_priority_t(pad || next >= priorities.size() ? std::uint8_t(0) : priorities[next]));
    if (pad) continue;
    ++next;
    auto const at = static_cast<std::size_t>(static_cast<int>(index));
    auto const path = names.file_path(index);
    bool const left_out = wanted.back() == lt::dont_download;
    bool const whole = at < done.size() && done[at] == files.file_size(index);
    if (left_out && !whole && !is_leftover(path)) handle.rename_file(index, path + std::string(leftover));
    else if (!left_out && is_leftover(path) && !is_leftover(files.file_path(index)))
      handle.rename_file(index, path.substr(0, path.size() - leftover.size()));
  }
  handle.prioritize_files(wanted);
}

void Session::trackers_set(rust::Str hash, rust::Slice<rust::String const> urls) const {
  std::vector<lt::announce_entry> next;
  for (auto const &url : urls) {
    lt::announce_entry entry{std::string(url)};
    entry.tier = static_cast<std::uint8_t>(std::min<std::size_t>(next.size(), 255));
    next.push_back(std::move(entry));
  }
  find(hash).replace_trackers(next);
}

void Session::peer_add(rust::Str hash, rust::Str address, std::uint16_t port) const {
  lt::error_code error;
  auto const parsed = lt::make_address(plain(address), error);
  check(error);
  find(hash).connect_peer({parsed, port});
}

rust::Vec<FileRow> Session::files(rust::Str hash) const {
  auto const handle = find(hash);
  rust::Vec<FileRow> out;
  auto const info = handle.torrent_file();
  if (!info) return out;
  auto const done = handle.file_progress(lt::torrent_handle::piece_granularity);
  auto const wanted = handle.get_file_priorities();
  auto const &files = info->layout();
  auto const renames = handle.get_renamed_files();
  lt::filenames const names(files, renames);
  for (auto const index : files.file_range()) {
    if (files.pad_file_at(index)) continue;
    auto const at = static_cast<std::size_t>(static_cast<int>(index));
    auto path = names.file_path(index);
    if (is_leftover(path) && !is_leftover(files.file_path(index))) path.resize(path.size() - leftover.size());
    out.push_back(FileRow{text(path), files.file_size(index), at < done.size() ? done[at] : 0,
                          at < wanted.size() ? static_cast<std::uint8_t>(wanted[at]) : std::uint8_t(4)});
  }
  return out;
}

rust::Vec<PeerRow> Session::peers(rust::Str hash) const {
  std::vector<lt::peer_info> found;
  find(hash).get_peer_info(found);
  rust::Vec<PeerRow> out;
  for (auto const &peer : found) {
    if (peer.flags & (lt::peer_info::connecting | lt::peer_info::handshake)) continue;
    PeerRow row;
    row.address = text(peer.remote_endpoint().address().to_string());
    row.client = text(peer.client);
    row.down = peer.payload_down_speed;
    row.up = peer.payload_up_speed;
    row.progress = static_cast<std::uint32_t>(peer.progress_ppm);
    row.seed = bool(peer.flags & lt::peer_info::seed);
    row.encrypted = bool(peer.flags & (lt::peer_info::rc4_encrypted | lt::peer_info::plaintext_encrypted | lt::peer_info::ssl_socket));
    row.utp = bool(peer.flags & lt::peer_info::utp_socket);
    row.incoming = !(peer.flags & lt::peer_info::outgoing_connection);
    out.push_back(std::move(row));
  }
  return out;
}

rust::Vec<TrackerRow> Session::trackers(rust::Str hash) const {
  rust::Vec<TrackerRow> out;
  for (auto const &entry : find(hash).trackers()) {
    TrackerRow row;
    row.url = text(entry.url);
    row.tier = entry.tier;
    row.working = false;
    row.tried = false;
    row.seeds = -1;
    row.peers = -1;
    std::string message;
    for (auto const &endpoint : entry.endpoints) {
      for (auto const version : {lt::protocol_version::V1, lt::protocol_version::V2}) {
        auto const &hash_entry = endpoint.info_hashes[version];
        row.working = row.working || (hash_entry.start_sent && !hash_entry.last_error);
        row.tried = row.tried || hash_entry.start_sent || hash_entry.fails > 0;
        row.seeds = std::max(row.seeds, hash_entry.scrape_complete);
        row.peers = std::max(row.peers, hash_entry.scrape_incomplete);
        if (!hash_entry.message.empty()) message = hash_entry.message;
        else if (hash_entry.last_error && message.empty()) message = hash_entry.last_error.message();
      }
    }
    row.message = text(row.working ? std::string() : message);
    out.push_back(std::move(row));
  }
  return out;
}

rust::Vec<std::uint8_t> Session::pieces(rust::Str hash) const {
  auto const status = find(hash).status(lt::torrent_handle::query_pieces);
  rust::Vec<std::uint8_t> out;
  for (auto const have : status.pieces) out.push_back(have ? 1 : 0);
  return out;
}

rust::Vec<StatusRow> Session::statuses() const {
  std::vector<std::pair<std::string, lt::torrent_handle>> all;
  {
    std::lock_guard<std::mutex> lock(guard_);
    all.assign(known_.begin(), known_.end());
  }
  rust::Vec<StatusRow> out;
  for (auto const &[name, handle] : all) {
    if (!handle.is_valid()) continue;
    lt::torrent_status status;
    try {
      status = handle.status(lt::torrent_handle::query_name);
    } catch (std::exception const &) {
      continue;
    }
    StatusRow row;
    row.hash = text(name);
    row.name = text(status.name);
    row.state = static_cast<std::uint8_t>(static_cast<int>(status.state));
    row.paused = bool(status.flags & lt::torrent_flags::paused);
    row.has_metadata = status.has_metadata;
    row.finished = status.is_finished;
    row.total = status.total_wanted;
    row.done = status.total_wanted_done;
    row.uploaded = status.all_time_upload;
    row.received = status.total_payload_download;
    row.down = status.download_payload_rate;
    row.up = status.upload_payload_rate;
    row.peers = status.num_peers;
    row.seeds = status.num_seeds;
    row.checked = static_cast<std::uint32_t>(status.progress_ppm);
    row.seeding_seconds = std::chrono::duration_cast<std::chrono::seconds>(status.finished_duration).count();
    row.error = text(status.errc ? status.errc.message() : std::string());
    out.push_back(std::move(row));
  }
  return out;
}

void Session::save(rust::Str hash) const {
  find(hash).save_resume_data(lt::torrent_handle::save_info_dict | lt::torrent_handle::flush_disk_cache);
}

rust::Vec<Event> Session::events(std::uint32_t wait) const {
  rust::Vec<Event> out;
  if (!session_.wait_for_alert(std::chrono::milliseconds(wait))) return out;
  std::vector<lt::alert *> alerts;
  session_.pop_alerts(&alerts);
  auto const push = [&](Kind kind, std::string const &hash, std::string const &message, std::vector<char> const &data) {
    out.push_back(Event{static_cast<std::uint8_t>(kind), text(hash), text(message), give(data)});
  };
  for (lt::alert *alert : alerts) {
    if (auto const *found = lt::alert_cast<lt::metadata_received_alert>(alert)) {
      push(Kind::metadata, name_of(found->handle.info_hashes()), {}, {});
    } else if (auto const *done = lt::alert_cast<lt::torrent_finished_alert>(alert)) {
      push(Kind::finished, name_of(done->handle.info_hashes()), {}, {});
    } else if (auto const *failed = lt::alert_cast<lt::torrent_error_alert>(alert)) {
      push(Kind::error, name_of(failed->handle.info_hashes()), failed->error.message(), {});
    } else if (auto const *disk = lt::alert_cast<lt::file_error_alert>(alert)) {
      push(Kind::error, name_of(disk->handle.info_hashes()), disk->error.message(), {});
    } else if (auto const *saved = lt::alert_cast<lt::save_resume_data_alert>(alert)) {
      push(Kind::saved, name_of(saved->handle.info_hashes()), {}, lt::write_resume_data_buf(saved->params));
    } else if (auto const *unsaved = lt::alert_cast<lt::save_resume_data_failed_alert>(alert)) {
      push(Kind::unsaved, name_of(unsaved->handle.info_hashes()), unsaved->error.message(), {});
    } else if (auto const *chosen = lt::alert_cast<lt::file_prio_alert>(alert)) {
      if (chosen->handle.is_valid() && !chosen->handle.status({}).is_finished) count_seeds_again(chosen->handle);
    } else if (auto const *renamed = lt::alert_cast<lt::file_renamed_alert>(alert)) {
      if (renamed->handle.is_valid()) renamed->handle.save_resume_data(lt::torrent_handle::save_info_dict);
    } else if (auto const *removed = lt::alert_cast<lt::torrent_removed_alert>(alert)) {
      push(Kind::removed, name_of(removed->info_hashes), {}, {});
    }
  }
  return out;
}

rust::Vec<std::uint8_t> Session::state() const {
  return give(lt::write_session_params_buf(session_.session_state(lt::session_handle::save_dht_state), lt::session_handle::save_dht_state));
}

std::uint16_t Session::port() const { return session_.listen_port(); }

}
