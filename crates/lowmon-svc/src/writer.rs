//! Segment yazıcı (spek §5): günlük UTC dosyası, 60 örnek = 1 şifreli blok, Seal, açılış kurtarma, state.bin.
//!
//! Dizin düzeni: `<root>/logs/YYYY-MM-DD.lwm`, `<root>/state/state.bin`.
//! Açılışta bugünün segmenti baştan doğrulanır; zincir + isim sözlüğü geri kurulur ve sona eklenir.
use lowmon_core::{
    codec::{BlockDecoder, BlockEncoder, Dict, EventKind, GapReason, Record, SCHEMA},
    crypto::{CryptoError, HEADER_LEN, Header, MAX_BLOCK, MasterKey, Opener, Sealer},
    metrics::{Sample, TopEntry},
    time::{DAY_MS, day_of, segment_name},
};
use std::{
    fs::{self, File, OpenOptions},
    io::{self, Write},
    path::{Path, PathBuf},
};

pub const SAMPLES_PER_BLOCK: u32 = 60;
/// Saat bu kadar geri alınırsa segment değişir; gece yarısındaki küçük eşitleme oynaması değiştirmez.
const BACK_MS: u64 = 3_600_000;

pub struct Writer {
    root: PathBuf,
    master: MasterKey,
    interval_ms: u32,
    seg: Segment,
    /// Mühürlenmiş ama henüz diske yazılamamış bloklar.
    out: Vec<u8>,
    /// Control::Pause sonrası: sonraki örnekten önce Gap(Paused) yazılır.
    paused: bool,
    /// Açılışta bozuk segment / doğrulanamayan kuyruk bulundu (Gap(Integrity) yazıldı).
    pub integrity: bool,
}

struct Segment {
    day: u64,
    id: u64,
    file: File,
    /// Dosyanın tam yazılmış bloklarla biten uzunluğu.
    len: u64,
    sealer: Sealer,
    enc: BlockEncoder,
    dict: Dict,
    in_block: u32,
    samples: u64,
    last_ts: Option<u64>,
}

/// state.bin: son segmentin zincir başı (spek §5.6). Ayrı ACL ile korunur (install).
#[derive(Debug, PartialEq)]
struct State {
    segment_id: u64,
    blocks: u64,
    prev: Vec<u8>,
}

const STATE_MAGIC: &[u8; 4] = b"LWMS";

impl State {
    fn encode(&self) -> Vec<u8> {
        let mut b = STATE_MAGIC.to_vec();
        b.extend_from_slice(&self.segment_id.to_le_bytes());
        b.extend_from_slice(&self.blocks.to_le_bytes());
        b.push(self.prev.len() as u8); // prev ≤ 64 B (başlık) ya da 16 B (tag)
        b.extend_from_slice(&self.prev);
        b
    }

    fn decode(b: &[u8]) -> Option<Self> {
        let u64_at = |i: usize| Some(u64::from_le_bytes(b.get(i..i + 8)?.try_into().ok()?));
        if b.get(..4)? != STATE_MAGIC {
            return None;
        }
        let len = *b.get(20)? as usize;
        Some(Self {
            segment_id: u64_at(4)?,
            blocks: u64_at(12)?,
            prev: b.get(21..21 + len)?.to_vec(),
        })
    }
}

fn crypto_err(e: CryptoError) -> io::Error {
    io::Error::other(format!("{e:?}"))
}

/// Var olan segmenti doğrulama sonucu.
struct Resumed {
    header: Header,
    sealer: Sealer,
    names: Vec<String>,
    samples: u64,
    last_ts: Option<u64>,
    clean: bool,    // son kayıt Seal ve kuyruk sağlam
    verified: bool, // state.bin zincir başı segmentte bulundu
    torn_at: Option<usize>,
}

enum Walk {
    Ok(Resumed),
    /// Başlık okunamadı veya ortada doğrulanmayan blok: dosya karantinaya.
    Corrupt(Option<u64>),
}

fn walk(master: &MasterKey, bytes: &[u8], state: Option<&State>) -> Walk {
    let Ok((header, mut opener)) = Opener::new(master, bytes) else {
        return Walk::Corrupt(None);
    };
    let corrupt = Walk::Corrupt(Some(header.segment_id));
    let st = state.filter(|s| s.segment_id == header.segment_id);
    let matches = |o: &Opener| st.is_some_and(|s| o.head() == (s.blocks, s.prev.as_slice()));
    let mut verified = matches(&opener);
    let (mut names, mut samples, mut last_ts, mut sealed, mut torn) =
        (Vec::new(), 0, None, false, false);
    loop {
        match opener.next() {
            None => break,
            Some(Ok(plain)) => {
                for rec in BlockDecoder::new(&plain, &mut names) {
                    let Ok(rec) = rec else { return corrupt };
                    sealed = matches!(rec, Record::Seal { .. });
                    if let Record::Sample(s) = rec {
                        samples += 1;
                        last_ts = Some(s.ts_unix_ms);
                    }
                }
                verified |= matches(&opener);
            }
            Some(Err(CryptoError::Truncated { .. })) => {
                torn = true;
                break;
            }
            Some(Err(_)) => return corrupt,
        }
    }
    // `state.bin` daha çok blok doğrulamıştı: yarım yazma değil, bozulma. Kırpmak arkadaki sağlam blokları silerdi.
    if torn && !verified && st.is_some() {
        return corrupt;
    }
    let torn_at = torn.then(|| opener.good_end());
    Walk::Ok(Resumed {
        header,
        sealer: opener.into_sealer(),
        names,
        samples,
        last_ts,
        clean: sealed && !torn,
        verified,
        torn_at,
    })
}

impl Writer {
    /// Bugünün segmentini açar (varsa doğrulayıp devam eder, yoksa oluşturur).
    pub fn open(
        root: &Path,
        master: MasterKey,
        interval_ms: u32,
        now_ms: u64,
        uptime_ms: u64,
    ) -> io::Result<Self> {
        Self::open_day(root, master, interval_ms, now_ms, Some(uptime_ms))
    }

    /// `uptime_ms = None`: çalışırken gün değişimi. `state.bin` o anda önceki segmenti gösterir →
    /// var olan dosyanın zincir başı onunla karşılaştırılmaz.
    fn open_day(
        root: &Path,
        master: MasterKey,
        interval_ms: u32,
        now_ms: u64,
        uptime_ms: Option<u64>,
    ) -> io::Result<Self> {
        fs::create_dir_all(root.join("logs"))?;
        fs::create_dir_all(root.join("state"))?;
        let state = fs::read(root.join("state").join("state.bin"))
            .ok()
            .and_then(|b| State::decode(&b));
        let day = day_of(now_ms);
        let path = root.join("logs").join(segment_name(day));
        let mut next_id = state.as_ref().map_or(1, |s| s.segment_id + 1);
        let mut gaps = Vec::new();
        let seg = match path.exists().then(|| fs::read(&path)).transpose()? {
            None => Self::create(root, &master, interval_ms, day, next_id, now_ms)?,
            Some(bytes) => match walk(&master, &bytes, state.as_ref()) {
                Walk::Ok(r) => {
                    if let Some(len) = r.torn_at {
                        OpenOptions::new()
                            .write(true)
                            .open(&path)?
                            .set_len(len as u64)?;
                    }
                    // Saat geri alındıysa son kayıt ileride kalabilir: ters boşluk yazılmaz
                    let from = r
                        .last_ts
                        .unwrap_or(r.header.created_unix * 1000)
                        .min(now_ms);
                    // PC son kayıttan sonra açıldıysa Boot (servis gecikmeli başlar, süre eşiği tutmaz)
                    let booted = uptime_ms.is_some_and(|up| now_ms.saturating_sub(up) > from);
                    let reason = match (r.clean, booted) {
                        (false, _) => GapReason::Crash,
                        (true, true) => GapReason::Boot,
                        (true, false) => GapReason::Paused,
                    };
                    gaps.push((from, reason));
                    if !r.verified && uptime_ms.is_some() {
                        gaps.push((from, GapReason::Integrity));
                    }
                    Segment {
                        day,
                        id: r.header.segment_id,
                        file: OpenOptions::new().append(true).open(&path)?,
                        len: r.torn_at.unwrap_or(bytes.len()) as u64,
                        sealer: r.sealer,
                        enc: BlockEncoder::default(),
                        dict: Dict::from_names(r.names),
                        in_block: 0,
                        samples: r.samples,
                        last_ts: None, // aradaki süre kurtarma gap'iyle kapsanıyor
                    }
                }
                Walk::Corrupt(id) => {
                    next_id = next_id.max(id.map_or(0, |i| i + 1));
                    fs::rename(&path, path.with_extension(format!("lwm.bad-{next_id}")))?;
                    gaps.push((now_ms, GapReason::Integrity));
                    Self::create(root, &master, interval_ms, day, next_id, now_ms)?
                }
            },
        };
        let mut w = Self {
            root: root.to_owned(),
            master,
            interval_ms,
            seg,
            out: Vec::new(),
            paused: false,
            integrity: gaps.iter().any(|g| g.1 == GapReason::Integrity),
        };
        for (from, reason) in gaps {
            w.seg.enc.gap(from, now_ms, reason);
        }
        Ok(w)
    }

    fn create(
        root: &Path,
        master: &MasterKey,
        interval_ms: u32,
        day: u64,
        id: u64,
        now_ms: u64,
    ) -> io::Result<Segment> {
        let header = Header::new(id, now_ms / 1000, interval_ms, SCHEMA).map_err(crypto_err)?;
        let path = root.join("logs").join(segment_name(day));
        let mut file = OpenOptions::new()
            .create_new(true)
            .append(true)
            .open(path)?;
        file.write_all(&header.to_bytes())?;
        let seg = Segment {
            day,
            id,
            file,
            len: HEADER_LEN as u64,
            sealer: Sealer::new(master, &header),
            enc: BlockEncoder::default(),
            dict: Dict::default(),
            in_block: 0,
            samples: 0,
            last_ts: None,
        };
        save_state(root, &seg)?;
        Ok(seg)
    }

    /// `Ok(true)`: örnekten önce Gap (Paused/Sleep) yazıldı ya da saat geri alındı → alarm süreleri sıfırlanmalı.
    pub fn sample(&mut self, s: &Sample) -> io::Result<bool> {
        let day = day_of(s.ts_unix_ms);
        // Saat geri alındı: gelecekteki günün dosyasında kalan örnekler Geçmiş'te ve Export'ta görünmez
        let back = s.ts_unix_ms + BACK_MS < self.seg.day * DAY_MS;
        if day > self.seg.day || back {
            self.close()?;
            let (last_ts, paused) = (self.seg.last_ts, self.paused);
            // create değil open: dosya önceden kalmış olabilir (yarım oluşturma, saat düzeltmesi)
            *self = Self::open_day(
                &self.root,
                self.master,
                self.interval_ms,
                s.ts_unix_ms,
                None,
            )?;
            // Boşluk gün dönümünü aşabilir (uyku, duraklama, dolu disk): yeni segmente yazılır
            (self.seg.last_ts, self.paused) = (last_ts.filter(|_| !back), paused);
        }
        // Lazy flush: dolu blok bir sonraki örnekte yazılır → aynı tick'in TopN'i örneğiyle aynı blokta kalır.
        // Hata sonda döner: bu örnek tampona girsin, blok sonraki flush'ta yeniden denenir.
        // Yarı sınır: okuyucu `MAX_BLOCK`'tan büyük bloğu bozuk sayar, günün kalanı da okunamaz olurdu
        let full = self.seg.enc.len() >= MAX_BLOCK / 2;
        let flushed = if full || self.seg.in_block >= SAMPLES_PER_BLOCK {
            self.flush()
        } else {
            Ok(())
        };
        let seg = &mut self.seg;
        let paused = std::mem::take(&mut self.paused);
        let gap = seg
            .last_ts
            .filter(|&last| paused || s.ts_unix_ms > last + 5 * self.interval_ms as u64);
        if let Some(last) = gap {
            let reason = if paused {
                GapReason::Paused
            } else {
                GapReason::Sleep
            };
            seg.enc.gap(last, s.ts_unix_ms, reason);
        }
        // Aynı gün içinde saat geri alındı: alarm süreleri eski zamandan sayılmasın
        let back = back || seg.last_ts.is_some_and(|last| s.ts_unix_ms < last);
        seg.enc.sample(s);
        seg.in_block += 1;
        seg.samples += 1;
        seg.last_ts = Some(s.ts_unix_ms);
        flushed.map(|()| gap.is_some() || back)
    }

    pub fn top(&mut self, top: &[TopEntry]) {
        self.seg.enc.top(top, &mut self.seg.dict);
    }

    /// Alarm / sistem olayı (ADR-0028); zamanı son örneğin ts'i.
    pub fn event(&mut self, kind: EventKind, name: &str, value: i64) {
        self.seg.enc.event(kind, name, value, &mut self.seg.dict);
    }

    /// Tamponu tek blok olarak yazar ve zincir başını state.bin'e kaydeder.
    /// Hata: mühürlü blok `out`'ta kalır (zincir ilerledi, atılırsa sonraki bloklar okunamaz), sonraki flush yazar.
    // shortcut: `out` sınırsız büyür (disk doluyken ~bir günlük segment kadar), sorun olursa üst sınır + yeni segment
    pub fn flush(&mut self) -> io::Result<()> {
        let seg = &mut self.seg;
        if !seg.enc.is_empty() {
            let plain = seg.enc.take();
            seg.in_block = 0;
            seg.sealer.seal(&plain, &mut self.out).map_err(crypto_err)?;
        }
        if self.out.is_empty() {
            return Ok(());
        }
        // Önceki denemeden kalan yarım yazma
        if seg.file.metadata()?.len() > seg.len {
            let path = self.root.join("logs").join(segment_name(seg.day));
            OpenOptions::new()
                .write(true)
                .open(path)?
                .set_len(seg.len)?;
        }
        seg.file.write_all(&self.out)?;
        // state.bin'den önce diske insin: elektrik kesintisinde zincir başı dosyadan ileride kalmasın
        // (~1 ms, dakikada bir). Hata: uzunluk ilerlemedi, sonraki flush kırpıp yeniden yazar.
        seg.file.sync_data()?;
        seg.len += self.out.len() as u64;
        self.out.clear();
        save_state(&self.root, seg)
    }

    /// ReloadConfig (ADR-0027): Sleep eşiği yeni aralığa; segment başlığı açılış aralığında kalır.
    pub fn set_interval(&mut self, interval_ms: u32) {
        self.interval_ms = interval_ms;
    }

    /// Control::Pause: tampon diske, sonraki örnekte Gap(Paused).
    pub fn pause(&mut self) -> io::Result<()> {
        self.paused = true;
        self.flush()
    }

    /// STOP / PRESHUTDOWN / gün dönümü: kalan örnekler + Seal bloğu.
    pub fn close(&mut self) -> io::Result<()> {
        self.flush()?;
        let seg = &mut self.seg;
        let (blocks, prev) = seg.sealer.head();
        let prev = prev.to_vec();
        seg.enc.seal(blocks, seg.samples, &prev);
        self.flush()
    }
}

fn save_state(root: &Path, seg: &Segment) -> io::Result<()> {
    let (blocks, prev) = seg.sealer.head();
    let st = State {
        segment_id: seg.id,
        blocks,
        prev: prev.to_vec(),
    };
    // ReplaceFileW hedefin (ayrı) ACL'ini korur; yarım yazım state.bin'i bozmaz.
    // shortcut: dizinde geçici dosya açma yetkisi yoksa eski düz yazıma düşer (servis ACL'i gerçek kurulumda doğrulanmadı)
    let (path, data) = (root.join("state").join("state.bin"), st.encode());
    lowmon_core::fs::write_atomic(&path, &data).or_else(|_| fs::write(&path, &data))
}

#[cfg(test)]
mod tests {
    use super::*;

    const KEY: MasterKey = [3; 32];
    const T0: u64 = 20_000 * DAY_MS + 1_000; // gün başı + 1 s
    const LONG_UP: u64 = 3_600_000;

    fn root(name: &str) -> PathBuf {
        let r = std::env::temp_dir().join(format!("lowmon-test-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&r);
        r
    }

    fn smp(ts: u64) -> Sample {
        Sample {
            ts_unix_ms: ts,
            cpu_total: 100,
            cpu_core: vec![1, 2],
            ..Default::default()
        }
    }

    fn seg_path(r: &Path, ts: u64) -> PathBuf {
        r.join("logs").join(segment_name(day_of(ts)))
    }

    /// Tüm segmenti doğrulayıp kayıtları döker; herhangi bir hata testte panik.
    fn records(path: &Path) -> Vec<Record> {
        let bytes = fs::read(path).unwrap();
        let (_, opener) = Opener::new(&KEY, &bytes).unwrap();
        let mut names = Vec::new();
        let mut out = Vec::new();
        for block in opener {
            for r in BlockDecoder::new(&block.unwrap(), &mut names) {
                out.push(r.unwrap());
            }
        }
        out
    }

    fn samples(recs: &[Record]) -> usize {
        recs.iter()
            .filter(|r| matches!(r, Record::Sample(_)))
            .count()
    }

    fn gaps(recs: &[Record]) -> Vec<GapReason> {
        recs.iter()
            .filter_map(|r| match r {
                Record::Gap { reason, .. } => Some(*reason),
                _ => None,
            })
            .collect()
    }

    fn write_n(w: &mut Writer, from: u64, n: u64) -> u64 {
        for i in 0..n {
            w.sample(&smp(from + i * 1000)).unwrap();
        }
        from + n * 1000
    }

    #[test]
    fn blocks_of_60_and_seal() {
        let r = root("blocks");
        let mut w = Writer::open(&r, KEY, 1000, T0, LONG_UP).unwrap();
        write_n(&mut w, T0, 130);
        w.close().unwrap();
        let recs = records(&seg_path(&r, T0));
        assert_eq!(samples(&recs), 130);
        assert!(gaps(&recs).is_empty());
        match recs.last().unwrap() {
            Record::Seal {
                block_count,
                sample_count,
                ..
            } => assert_eq!((*block_count, *sample_count), (3, 130)),
            other => panic!("son kayıt Seal değil: {other:?}"),
        }
    }

    #[test]
    fn clean_restart_appends_with_paused_gap_and_keeps_dict() {
        let r = root("restart");
        let top = [TopEntry {
            pid: 1,
            cpu: 5,
            ws_kb: 10,
            name: "a.exe".into(),
        }];
        let mut w = Writer::open(&r, KEY, 1000, T0, LONG_UP).unwrap();
        let t = write_n(&mut w, T0, 50);
        w.top(&top);
        w.close().unwrap();
        let mut w = Writer::open(&r, KEY, 1000, t + 600_000, LONG_UP).unwrap();
        w.top(&top);
        write_n(&mut w, t + 600_000, 10);
        w.close().unwrap();
        let recs = records(&seg_path(&r, T0));
        assert_eq!(samples(&recs), 60);
        assert_eq!(gaps(&recs), [GapReason::Paused]);
        let tops = recs
            .iter()
            .filter(|r| matches!(r, Record::Top(t) if t[0].name == "a.exe"))
            .count();
        assert_eq!(tops, 2);
    }

    #[test]
    fn boot_when_uptime_short() {
        let r = root("boot");
        let mut w = Writer::open(&r, KEY, 1000, T0, LONG_UP).unwrap();
        let t = write_n(&mut w, T0, 5);
        w.close().unwrap();
        let mut w = Writer::open(&r, KEY, 1000, t + 60_000, 30_000).unwrap();
        w.close().unwrap();
        // Gecikmeli başlatma: servis açılıştan 150 s sonra gelir, yine Boot
        let mut w = Writer::open(&r, KEY, 1000, t + 600_000, 150_000).unwrap();
        w.close().unwrap();
        assert_eq!(
            gaps(&records(&seg_path(&r, T0))),
            [GapReason::Boot, GapReason::Boot]
        );
    }

    /// Saat bir ay ileri gidip düzelir: örnekler yine bugünün dosyasında, "bozuk bölüm" ve ters boşluk yok.
    #[test]
    fn clock_set_back_returns_to_today() {
        let r = root("back");
        let future = T0 + 30 * DAY_MS;
        let mut w = Writer::open(&r, KEY, 1000, T0, LONG_UP).unwrap();
        let t = write_n(&mut w, T0, 5);
        w.sample(&smp(future)).unwrap();
        assert!(w.sample(&smp(t)).unwrap()); // alarm süreleri sıfırlanır
        write_n(&mut w, t + 1000, 4);
        w.sample(&smp(future + 1000)).unwrap(); // yine ileri: dosya zaten var
        w.sample(&smp(T0)).unwrap(); // son kayıttan da geri
        w.close().unwrap();
        let recs = records(&seg_path(&r, T0));
        assert_eq!(samples(&recs), 11);
        assert!(!gaps(&recs).contains(&GapReason::Integrity));
        assert!(recs.iter().all(|r| match r {
            Record::Gap { from_ms, to_ms, .. } => from_ms <= to_ms,
            _ => true,
        }));
        // Gece yarısındaki küçük oynama dosya değiştirmez, yalnız alarm sürelerini sıfırlar
        let r = root("back2");
        let mut w = Writer::open(&r, KEY, 1000, T0, LONG_UP).unwrap();
        assert!(!w.sample(&smp(T0)).unwrap());
        assert!(w.sample(&smp(T0 - 5_000)).unwrap());
        assert!(!w.sample(&smp(T0 - 4_000)).unwrap());
        w.close().unwrap();
        assert_eq!(samples(&records(&seg_path(&r, T0))), 3);
    }

    /// Çok süreçli / çok çekirdekli PC: blok 60 örnek dolmadan okunabilir sınıra yaklaşınca yazılır.
    #[test]
    fn big_block_is_flushed_before_the_reader_limit() {
        let r = root("big");
        let mut w = Writer::open(&r, KEY, 1000, T0, LONG_UP).unwrap();
        for i in 0..50 {
            w.sample(&smp(T0 + i * 1000)).unwrap();
            // her ad yeni: tick başına ~25 KB, toplam sınırın üstünde
            let top: Vec<TopEntry> = (0..100)
                .map(|n| TopEntry {
                    pid: n,
                    cpu: 0,
                    ws_kb: 0,
                    name: format!("{i}-{n}{}", "x".repeat(250)),
                })
                .collect();
            w.top(&top);
        }
        w.close().unwrap();
        assert_eq!(samples(&records(&seg_path(&r, T0))), 50);
    }

    #[test]
    fn explicit_flush_makes_partial_block_readable_and_continues() {
        let r = root("flush");
        let mut w = Writer::open(&r, KEY, 1000, T0, LONG_UP).unwrap();
        let t = write_n(&mut w, T0, 10);
        w.flush().unwrap(); // Export öncesi
        assert_eq!(samples(&records(&seg_path(&r, T0))), 10);
        write_n(&mut w, t, 60);
        w.close().unwrap();
        let recs = records(&seg_path(&r, T0));
        assert_eq!(samples(&recs), 70);
        assert!(gaps(&recs).is_empty());
    }

    #[test]
    fn pause_writes_paused_gap_even_when_short() {
        let r = root("pause");
        let mut w = Writer::open(&r, KEY, 1000, T0, LONG_UP).unwrap();
        let t = write_n(&mut w, T0, 5);
        assert!(!w.integrity);
        w.pause().unwrap();
        // 2 s duraklama: Sleep eşiğinin (5 aralık) altında ama Paused yine yazılır
        assert!(w.sample(&smp(t + 2_000)).unwrap(), "gap bildirilmeli");
        assert!(!w.sample(&smp(t + 3_000)).unwrap());
        write_n(&mut w, t + 4_000, 1);
        w.close().unwrap();
        let recs = records(&seg_path(&r, T0));
        assert_eq!(samples(&recs), 8);
        assert_eq!(gaps(&recs), [GapReason::Paused]);
    }

    #[test]
    fn crash_loses_only_unflushed_samples() {
        let r = root("crash");
        let mut w = Writer::open(&r, KEY, 1000, T0, LONG_UP).unwrap();
        let t = write_n(&mut w, T0, 70);
        drop(w); // close yok = çökme
        let mut w = Writer::open(&r, KEY, 1000, t, LONG_UP).unwrap();
        w.close().unwrap();
        let recs = records(&seg_path(&r, T0));
        assert_eq!(samples(&recs), 60);
        assert_eq!(gaps(&recs), [GapReason::Crash]);
    }

    #[test]
    fn torn_tail_is_trimmed() {
        let r = root("torn");
        let mut w = Writer::open(&r, KEY, 1000, T0, LONG_UP).unwrap();
        let t = write_n(&mut w, T0, 61); // 61. örnek ilk bloğu yazdırır
        drop(w);
        let p = seg_path(&r, T0);
        OpenOptions::new()
            .append(true)
            .open(&p)
            .unwrap()
            .write_all(&[100, 0, 0, 0, 1, 2])
            .unwrap(); // geçerli len, eksik gövde = yarım yazma
        let mut w = Writer::open(&r, KEY, 1000, t, LONG_UP).unwrap();
        write_n(&mut w, t, 10);
        w.close().unwrap();
        let recs = records(&p); // panik yok = yarım blok kırpıldı
        assert_eq!(samples(&recs), 70); // 60 kalıcı + 10 yeni; bellekte kalan 1 kayıp
        assert_eq!(gaps(&recs), [GapReason::Crash]);
    }

    #[test]
    fn tail_cut_at_block_boundary_is_flagged_by_state() {
        let r = root("cut");
        let p = seg_path(&r, T0);
        let mut w = Writer::open(&r, KEY, 1000, T0, LONG_UP).unwrap();
        let t = write_n(&mut w, T0, 61);
        let after_first = fs::metadata(&p).unwrap().len();
        let t = write_n(&mut w, t, 60); // 121. örnek ikinci bloğu yazdırır
        drop(w);
        OpenOptions::new()
            .write(true)
            .open(&p)
            .unwrap()
            .set_len(after_first)
            .unwrap();
        let mut w = Writer::open(&r, KEY, 1000, t, LONG_UP).unwrap();
        w.close().unwrap();
        assert_eq!(gaps(&records(&p)), [GapReason::Crash, GapReason::Integrity]);
    }

    #[test]
    fn corrupt_segment_is_quarantined() {
        let r = root("corrupt");
        let p = seg_path(&r, T0);
        let mut w = Writer::open(&r, KEY, 1000, T0, LONG_UP).unwrap();
        let t = write_n(&mut w, T0, 120);
        drop(w);
        let mut bytes = fs::read(&p).unwrap();
        bytes[HEADER_LEN + 40] ^= 1; // blok 0 içi
        fs::write(&p, &bytes).unwrap();
        let mut w = Writer::open(&r, KEY, 1000, t, LONG_UP).unwrap();
        assert!(w.integrity);
        w.close().unwrap();
        assert!(p.with_extension("lwm.bad-2").exists());
        let recs = records(&p);
        assert_eq!(gaps(&recs), [GapReason::Integrity]);
        assert_eq!(Header::parse(&fs::read(&p).unwrap()).unwrap().segment_id, 2);
    }

    /// Bozuk uzunluk alanı "yarım kuyruk" gibi görünür; daha önce doğrulanmış bloklar kırpılmaz.
    #[test]
    fn damaged_length_is_quarantined_not_trimmed() {
        let r = root("length");
        let p = seg_path(&r, T0);
        let mut w = Writer::open(&r, KEY, 1000, T0, LONG_UP).unwrap();
        let t = write_n(&mut w, T0, 121);
        drop(w);
        let mut bytes = fs::read(&p).unwrap();
        bytes[HEADER_LEN + 2] ^= 8; // blok 0 uzunluğu + 512 KB: dosyanın sonunu aşar
        fs::write(&p, &bytes).unwrap();
        let mut w = Writer::open(&r, KEY, 1000, t, LONG_UP).unwrap();
        assert!(w.integrity);
        w.close().unwrap();
        assert_eq!(fs::read(p.with_extension("lwm.bad-2")).unwrap(), bytes);
        assert_eq!(gaps(&records(&p)), [GapReason::Integrity]);
    }

    #[test]
    fn day_rollover_seals_previous_segment() {
        let r = root("rollover");
        let start = T0 + DAY_MS - 31_000; // gece yarısından 30 s önce
        let mut w = Writer::open(&r, KEY, 1000, start, LONG_UP).unwrap();
        write_n(&mut w, start, 60);
        w.close().unwrap();
        let first = records(&seg_path(&r, start));
        let second = records(&seg_path(&r, start + 60_000));
        assert!(matches!(first.last(), Some(Record::Seal { .. })));
        assert_eq!(samples(&first) + samples(&second), 60);
        assert!(samples(&first) >= 30 && samples(&second) >= 29);
        let id = |ts| {
            Header::parse(&fs::read(seg_path(&r, ts)).unwrap())
                .unwrap()
                .segment_id
        };
        assert_eq!(id(start + 60_000), id(start) + 1);
    }

    /// Diske yazılamayan blok zinciri koparmamalı; araya giren yarım yazma kırpılmalı.
    #[test]
    fn failed_write_is_retried_without_breaking_chain() {
        let r = root("diskfull");
        let p = seg_path(&r, T0);
        let mut w = Writer::open(&r, KEY, 1000, T0, LONG_UP).unwrap();
        let t = write_n(&mut w, T0, 60);
        let good = std::mem::replace(&mut w.seg.file, File::open(&p).unwrap()); // salt okunur: yazma hatası
        assert!(w.flush().is_err());
        (&good).write_all(&[100, 0, 0, 0, 1, 2]).unwrap(); // yarım yazma
        w.seg.file = good;
        write_n(&mut w, t, 60);
        w.close().unwrap();
        assert_eq!(samples(&records(&p)), 120);
    }

    /// Gün dönümünde disk doluysa boş dosya kalabilir; sonraki örnek onu aşıp yazmaya devam etmeli.
    #[test]
    fn rollover_recovers_from_leftover_segment() {
        let r = root("leftover");
        let start = T0 + DAY_MS - 3_000;
        let next = start + 5_000;
        let mut w = Writer::open(&r, KEY, 1000, start, LONG_UP).unwrap();
        fs::write(seg_path(&r, next), b"").unwrap();
        write_n(&mut w, start, 1);
        write_n(&mut w, next, 5);
        w.close().unwrap();
        assert_eq!(samples(&records(&seg_path(&r, next))), 5);
    }

    /// Uyku / duraklama UTC gün dönümünü (TSİ 03:00) aşsa da boşluk yeni segmente yazılır.
    #[test]
    fn gap_across_midnight_is_recorded() {
        let r = root("midnightgap");
        let start = T0 + DAY_MS - 3_600_000;
        let wake = start + 8 * 3_600_000;
        let mut w = Writer::open(&r, KEY, 1000, start, LONG_UP).unwrap();
        write_n(&mut w, start, 5);
        assert!(w.sample(&smp(wake)).unwrap());
        write_n(&mut w, wake + 1000, 5);
        w.pause().unwrap();
        assert!(w.sample(&smp(wake + DAY_MS)).unwrap());
        w.close().unwrap();
        let recs = records(&seg_path(&r, wake));
        assert!(matches!(
            recs[0],
            Record::Gap { from_ms, to_ms, reason: GapReason::Sleep }
                if from_ms == start + 4_000 && to_ms == wake
        ));
        assert_eq!(
            gaps(&records(&seg_path(&r, wake + DAY_MS))),
            [GapReason::Paused]
        );
    }

    /// Yazma hatası veren örnek de tamponda kalır; hata yine bildirilir.
    #[test]
    fn failing_flush_keeps_its_sample() {
        let r = root("keepsample");
        let p = seg_path(&r, T0);
        let mut w = Writer::open(&r, KEY, 1000, T0, LONG_UP).unwrap();
        let t = write_n(&mut w, T0, 60);
        let good = std::mem::replace(&mut w.seg.file, File::open(&p).unwrap()); // salt okunur
        let errs = (0..180)
            .filter(|i| w.sample(&smp(t + i * 1000)).is_err())
            .count();
        assert_eq!(errs, 3);
        w.seg.file = good;
        w.close().unwrap();
        assert_eq!(samples(&records(&p)), 240);
    }

    /// Gün dönümünde disk dolu: yazılamayan süre, disk açılınca boşluk olarak işaretlenir.
    #[test]
    fn full_disk_over_midnight_leaves_gap() {
        let r = root("fullmidnight");
        let next = T0 - 1_000 + DAY_MS;
        let start = next - 5_000;
        let mut w = Writer::open(&r, KEY, 1000, start, LONG_UP).unwrap();
        write_n(&mut w, start, 5);
        let good = std::mem::replace(&mut w.seg.file, File::open(seg_path(&r, start)).unwrap());
        assert!((0..100).all(|i| w.sample(&smp(next + i * 1000)).is_err()));
        w.seg.file = good;
        assert!(w.sample(&smp(next + 100_000)).unwrap());
        w.close().unwrap();
        assert_eq!(samples(&records(&seg_path(&r, start))), 5);
        assert_eq!(gaps(&records(&seg_path(&r, next))), [GapReason::Sleep]);
    }

    #[test]
    fn state_round_trip() {
        let s = State {
            segment_id: 7,
            blocks: 3,
            prev: vec![1; 16],
        };
        assert_eq!(State::decode(&s.encode()), Some(s));
        assert_eq!(State::decode(b"junk"), None);
    }
}
