type Define = (&'static str, Option<&'static str>);

pub fn defines(windows: bool) -> Vec<Define> {
    let mut all: Vec<Define> = vec![
        ("BOOST_ASIO_NO_DEPRECATED", None),
        ("BOOST_SYSTEM_USE_UTF8", None),
        ("BOOST_EXCEPTION_DISABLE", None),
        ("BOOST_ASIO_HAS_STD_CHRONO", None),
        ("BOOST_ASIO_ENABLE_CANCELIO", None),
        ("BOOST_ALL_NO_LIB", None),
        ("TORRENT_USE_OPENSSL", None),
        ("TORRENT_USE_LIBCRYPTO", None),
        ("TORRENT_SSL_PEERS", None),
        ("OPENSSL_NO_SSL2", None),
        ("OPENSSL_NO_SSL3", None),
        ("NDEBUG", None),
        ("TORRENT_ABI_VERSION", Some("100")),
        ("TORRENT_USE_I2P", Some("0")),
        ("TORRENT_USE_RTC", Some("0")),
    ];
    if windows {
        all.extend([
            ("WIN32_LEAN_AND_MEAN", None),
            ("NOMINMAX", None),
            ("_WIN32_WINNT", Some("0x0A00")),
            ("_CRT_SECURE_NO_DEPRECATE", None),
            ("_SCL_SECURE_NO_DEPRECATE", None),
        ]);
    } else {
        all.push(("_FILE_OFFSET_BITS", Some("64")));
    }
    all
}
