//! LowDeck PC sunucusu (LowDeck ADR-0002/0003, LM ADR-0031). Kullanıcı oturumunda, tray süreci içinde çalışır.
//! Tray'den bağımsız: `start(cfg) -> Running`; menü/ikon tray'in işi (`Hub::on_client`).
//!
//! Thread modeli (async yok, polling yok):
//! - accept: loopback'te ≤ 4 pencere (ADR-0103); LAN'da ≤ 4 telefon, aynı IP eskisinin yerine (ADR-0036).
//! - client: telefondan okur, komutları audio/media thread'lerine kanalla iletir.
//! - audio / media (`win.rs`): COM/WinRT nesnelerinin sahibi, `recv`'de bloklu;
//!   Windows olayları (volume callback, SMTC event) kanala mesaj bırakır.
//! - lowmon (`lowmon.rs`): telefon metriklere aboneyken `\\.\pipe\LowMonitor`'a Viewer
//!   olarak bağlanır; abone yokken pipe kapalı, thread `Want`'ta uyur.
//! - `Hub`: son durumu tutar, yalnız gerçekten değişince istemciye push eder.

// Windows dışında yalnız testler derlenir (CI Linux); gerisi kullanılmaz.
#![cfg_attr(not(windows), allow(dead_code, unused_imports))]

use lowdeck_proto::*;
use std::io::{BufReader, BufWriter};
use std::net::{IpAddr, Shutdown, TcpListener, TcpStream, UdpSocket};
use std::sync::Arc;
use std::time::Duration;

#[macro_use]
pub mod log;
mod aicfg;
pub mod procs;
mod report;
pub mod tomlw;
/// Tray AI yayını için (ADR-0032).
pub use lowdeck_proto::{AI_TEXT_MAX, AiUsage, AiWindow, EventItem, Sensors};
mod lowmon;
pub use lowmon::MINUTE_ABOVE_MS;
#[cfg(windows)]
pub use lowmon::ram_total_kb;
#[cfg(windows)]
mod power;
#[cfg(windows)]
mod win;
#[cfg(windows)]
pub use win::utc_offset_s;

mod config;
mod hub;
mod server;
pub use {config::*, hub::*, server::*};

#[cfg(not(test))]
const HELLO_TIMEOUT: Duration = Duration::from_secs(5);
#[cfg(test)]
const HELLO_TIMEOUT: Duration = Duration::from_millis(300);
/// İstemci 25 s'de bir ping atar; bu sürede hiçbir şey gelmezse bağlantı ölü.
const READ_TIMEOUT: Duration = Duration::from_secs(90);
/// Yavaş/kaybolmuş istemci Hub kilidini bu süreden uzun tutamaz.
const WRITE_TIMEOUT: Duration = Duration::from_secs(2);
/// Win32 `ERROR_NOT_SUPPORTED`: güç komutu bu arka uçta yok (Windows dışı, test).
const ERROR_NOT_SUPPORTED: i32 = 50;

#[cfg(test)]
mod loopback_tests;

#[cfg(test)]
mod tests;
