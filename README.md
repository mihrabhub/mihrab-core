# mihrab-core

Shared, memory-safe Rust core powering the **Mihrab** Desktop and Mobile applications ([mihrabhub.com](https://mihrabhub.com)).

## Modules

- **Prayer & Astronomy (`solar`, `prayer_day`, `method_catalog`, `geography`)**: USNO solar equations, 23-country official calibration rules, Qibla bearing, and location resolution.
- **Quran, Tajweed & Wird (`quran`, `tajweed`, `wird`, `dsl`)**: Offline Quran navigation, Tajweed rules engine, daily wird planning, and recitation DSL parser.
- **Adhkar, Hadith & Library (`adhkar`, `hadith`, `library`, `search`)**: Structured Islamic texts, Arabic search, and offline audio cache management.
- **Sync, Notifications & Settings (`sync`, `sync_contract`, `sync_phone`, `notify`, `config`)**: Encrypted local-network synchronization between Mihrab Desktop and Mihrab Mobile, notification scheduling, and settings management.

## Building & Testing

```bash
cargo check
cargo test
```

## Looking for the Standalone Prayer-Time Library?

This repository is the internal shared application core for Mihrab Desktop and Mobile (strictly non-commercial). If you want to embed Mihrab's calibrated prayer-time engine in your own free or commercial app (Rust, Python, JavaScript/WASM, Kotlin, Swift, Dart, or C), use the official library **[mihrab-prayer](https://github.com/mihrabhub/mihrab-prayer)**:

```bash
cargo add mihrab-prayer     # Rust
pip install mihrab-prayer   # Python
npm i mihrab-prayer         # JavaScript / TypeScript
```

## Related Links

- Website: [mihrabhub.com](https://mihrabhub.com)
- Prayer-time library: [github.com/mihrabhub/mihrab-prayer](https://github.com/mihrabhub/mihrab-prayer)
- Verification suite: [github.com/mihrabhub/prayer-calibration](https://github.com/mihrabhub/prayer-calibration)
- Live benchmarks: [github.com/mihrabhub/prayer-benchmarks](https://github.com/mihrabhub/prayer-benchmarks)

## License

Licensed under the **Mihrab Non-Commercial Islamic Waqf License** — see [`LICENSE`](LICENSE). Strictly non-commercial.
