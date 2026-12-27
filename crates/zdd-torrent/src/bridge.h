#pragma once

#include <memory>
#include <mutex>
#include <string>
#include <unordered_map>

#include <libtorrent/session.hpp>
#include <libtorrent/torrent_handle.hpp>

#include "rust/cxx.h"

namespace zdd {

struct Tuning;
struct FileRow;
struct Preview;
struct PeerRow;
struct TrackerRow;
struct StatusRow;
struct Event;

class Session {
public:
  explicit Session(lt::session_params params);

  void treat_everyone_alike() const;
  void count_seeds_again(lt::torrent_handle const &handle) const;
  void tune(Tuning const &tuning) const;
  rust::String add(rust::Str uri, rust::Slice<std::uint8_t const> torrent, rust::Slice<std::uint8_t const> resume,
                   rust::Str folder, rust::Slice<std::uint8_t const> priorities, rust::Str root) const;
  void begin(rust::Str hash, rust::Str folder, rust::Slice<std::uint8_t const> priorities, rust::Str root) const;
  void pause(rust::Str hash) const;
  void resume(rust::Str hash) const;
  void remove(rust::Str hash, bool files) const;
  void recheck(rust::Str hash) const;
  void announce(rust::Str hash) const;
  void limit(rust::Str hash, std::int32_t down, std::int32_t up) const;
  void sequential(rust::Str hash, bool on) const;
  void choose(rust::Str hash, rust::Slice<std::uint8_t const> priorities) const;
  void trackers_set(rust::Str hash, rust::Slice<rust::String const> urls) const;
  void peer_add(rust::Str hash, rust::Str address, std::uint16_t port) const;
  rust::Vec<FileRow> files(rust::Str hash) const;
  rust::Vec<PeerRow> peers(rust::Str hash) const;
  rust::Vec<TrackerRow> trackers(rust::Str hash) const;
  rust::Vec<std::uint8_t> pieces(rust::Str hash) const;
  rust::Vec<StatusRow> statuses() const;
  void save(rust::Str hash) const;
  rust::Vec<Event> events(std::uint32_t wait) const;
  rust::Vec<std::uint8_t> state() const;
  std::uint16_t port() const;

private:
  lt::torrent_handle find(rust::Str hash) const;

  mutable lt::session session_;
  mutable std::mutex guard_;
  mutable std::unordered_map<std::string, lt::torrent_handle> known_;
};

std::unique_ptr<Session> open_session(rust::Slice<std::uint8_t const> state, Tuning const &tuning);
Preview inspect(rust::Slice<std::uint8_t const> torrent);
Preview magnet_hash(rust::Str uri);

}
