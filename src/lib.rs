//! # mihrab-core
//!
//! Complete shared, memory-safe Rust core for **Mihrab** (Desktop via Tauri, Mobile via JNI/UniFFI or WASM).
//!
//! Modules:
//! - [`solar`]: Local astronomical solar position, prayer times, regional calibration, next prayer, and Qibla bearing.
//! - [`quran`]: Quran Wird bounds, progress calculation, and surah/page/hizb/juz range math.
//! - [`tajweed`]: Tajweed rules knowledge base, rule lookup, and ayah/word rule analyzer (Hafs).
//! - [`search`]: Fast Arabic/multilingual surah, hadith, and adhkar normalization & search.
//! - [`dsl`]: Recitation repeat command language (DSL) parser, block scoping, and validator.
//! - [`cache`]: Offline recitation cache index with deterministic LRU eviction.
//! - [`sync`]: Local device-to-device sync contract, pairing validation, and conflict resolution.
//! - [`adhkar`]: Hisn al-Muslim groups, chapters and diacritic-insensitive search.
//! - [`hadith`]: Hadith library, rotation, sharh, Markdown export and HadeethEnc parsing for both apps.
//! - [`wird`]: Quran wird assignments, random daily wird, progress, bookmarks, unit/riwaya conversion, reminders.
//! - [`notify`]: Notification planning (prayer, pre-prayer, wird, lesson, custom reminders) for both apps.
//! - [`sync_contract`] / [`sync_phone`]: Local-sync wire contract (shared) and the phone client (pairing, exchange).
//! - [`performance`], [`resource`], [`feedback`]: Performance profiles, network policy and usage, bug-report and support links.
//! - [`geography`], [`prayer_day`]: Countries, cities, location rules, and the day's prayer data every screen uses.
//! - [`config`]: Settings engine (defaults, merge, notification settings, sync edit clocks) for both apps.

pub mod adhkar;
pub mod cache;
pub mod config;
pub mod dev_auth;
pub mod hadith;
pub mod library;
pub mod notify;
pub mod wird;
pub mod performance;
pub mod resource;
pub mod feedback;
pub mod geography;
pub mod prayer_day;
pub mod method_catalog;
pub mod dsl;
pub mod quran;
pub mod search;
pub mod solar;
pub mod sync;
pub mod sync_contract;
pub mod sync_phone;
pub mod tajweed;

pub mod api;
