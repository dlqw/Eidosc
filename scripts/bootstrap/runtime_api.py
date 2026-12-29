"""Required exports of the native runtime for all supported SDKs."""

SERVICES = {"eidos_host_" + key for key in ("alloc", "realloc", "free", "abort")}
PUBLIC = set("""arg atomic category clock close codec codec_size f32 f64 fixed host_target
    locale matches net net_capacity open parse_f32 parse_f64 parse_integer part_count pause
    read_block render replace_copy replace_length scalars seed shift sleep split split_until
    stdio system terminal text trim try_close try_open unicode unicode_size utf8 valid_prefix
    wait_word wide write zone zone_offset""".split())
REQUIRED = {"eidos_rt_" + key for key in PUBLIC} | SERVICES | {
    "eidos_start", "eidos_host_main", "eidos_host_putchar", "eidos_cpu_count", "eidos_join", "eidos_launch",
    "eidos_lock", "eidos_unlock", "eidos_release", "eidos_reserve",
}
