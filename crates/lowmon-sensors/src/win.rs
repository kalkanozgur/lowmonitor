//! Win32 katmanı: D3DKMT (GPU), disk aktif süresi ve sıcaklığı, PDH termal bölge.
use crate::{
    ADAPTER_SOFTWARE, Reading, Sources, busy_pct, hwinfo_cpu_c, kelvin_to_c, parse_disk_temp,
    pick_adapter, second_adapter, svc_value, usage_pct,
};
use std::collections::HashMap;
use std::ptr;
use std::time::Instant;
use windows_sys::Wdk::Graphics::Direct3D::{
    D3DKMT_ADAPTER_PERFDATA, D3DKMT_ADAPTERINFO, D3DKMT_ADAPTERTYPE, D3DKMT_CLOSEADAPTER,
    D3DKMT_ENUMADAPTERS2, D3DKMT_QUERYADAPTERINFO, D3DKMT_QUERYSTATISTICS,
    D3DKMT_QUERYSTATISTICS_ADAPTER, D3DKMT_QUERYSTATISTICS_NODE,
    D3DKMT_QUERYSTATISTICS_PROCESS_NODE, D3DKMTCloseAdapter, D3DKMTEnumAdapters2,
    D3DKMTQueryAdapterInfo, D3DKMTQueryStatistics, KMTQAITYPE_ADAPTERPERFDATA,
    KMTQAITYPE_ADAPTERTYPE,
};
use windows_sys::Win32::Devices::DeviceAndDriverInstallation::{
    CM_GETIDLIST_FILTER_CLASS, CM_GETIDLIST_FILTER_PRESENT, CM_Get_DevNode_PropertyW,
    CM_Get_Device_ID_List_SizeW, CM_Get_Device_ID_ListW, CM_LOCATE_DEVNODE_NORMAL,
    CM_Locate_DevNodeW, CR_SUCCESS,
};
use windows_sys::Win32::Devices::Properties::DEVPKEY_Device_PowerData;
use windows_sys::Win32::Foundation::{CloseHandle, DEVPROPKEY, HANDLE, INVALID_HANDLE_VALUE, LUID};
use windows_sys::Win32::Storage::FileSystem::{
    CreateFileW, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING,
};
use windows_sys::Win32::System::IO::DeviceIoControl;
use windows_sys::Win32::System::Ioctl::{
    DISK_PERFORMANCE, IOCTL_DISK_PERFORMANCE, IOCTL_STORAGE_QUERY_PROPERTY, PropertyStandardQuery,
    STORAGE_PROPERTY_QUERY, StorageDeviceTemperatureProperty,
};
use windows_sys::Win32::System::Memory::{
    FILE_MAP_READ, MEMORY_BASIC_INFORMATION, MapViewOfFile, OpenFileMappingW, UnmapViewOfFile,
    VirtualQuery,
};
use windows_sys::Win32::System::Performance::{
    PDH_FMT_COUNTERVALUE_ITEM_W, PDH_FMT_DOUBLE, PDH_MORE_DATA, PdhAddEnglishCounterW,
    PdhCloseQuery, PdhCollectQueryData, PdhGetFormattedCounterArrayW, PdhOpenQueryW,
};
use windows_sys::Win32::System::SystemInformation::GetTickCount64;
use windows_sys::Win32::System::Threading::{
    EVENT_MODIFY_STATE, OpenEventW, OpenProcess, PROCESS_QUERY_INFORMATION,
    PROCESS_QUERY_LIMITED_INFORMATION, SetEvent,
};
use windows_sys::core::GUID;

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(Some(0)).collect()
}

// ---------------- GPU: D3DKMT (Görev Yöneticisi'nin yolu; üretici DLL'i yok) ----------------

/// Çalışmış düğümler bu kadar okumada bir yeniden taranır (yeni başlayan motorlar görünsün).
const RESCAN_EVERY: u32 = 30;

// Uyuyan ayrık GPU'ya gönderilen her D3DKMT sorgusu onu D0'a kaldırır (ADR-0091); güç durumu PnP'den
// okunur, bu aygıta dokunmaz.

/// Adaptör LUID'inin aygıt özelliği (display sınıfı).
const DEVPKEY_GPU_LUID: DEVPROPKEY = DEVPROPKEY {
    fmtid: GUID::from_u128(0x60b193cb_5276_4d0f_96fc_f173abad3ec6),
    pid: 2,
};

/// Sabit boylu aygıt özelliği; yoksa / sığmazsa `None`.
fn devnode_prop<const N: usize>(dev: u32, key: &DEVPROPKEY) -> Option<[u8; N]> {
    let mut buf = [0u8; N];
    let (mut kind, mut len) = (0, N as u32);
    // SAFETY: tampon boyutuyla verilir; diğer çıktılar yerel.
    let r = unsafe { CM_Get_DevNode_PropertyW(dev, key, &mut kind, buf.as_mut_ptr(), &mut len, 0) };
    (r == CR_SUCCESS).then_some(buf)
}

/// Display sınıfında LUID'i eşleşen aygıt düğümü.
fn find_devnode(luid: LUID) -> Option<u32> {
    let want = (u64::from(luid.HighPart as u32) << 32) | u64::from(luid.LowPart);
    let class = wide("{4d36e968-e325-11ce-bfc1-08002be10318}");
    let flags = CM_GETIDLIST_FILTER_CLASS | CM_GETIDLIST_FILTER_PRESENT;
    let mut len = 0u32;
    // SAFETY: filtre NUL sonlu; boy çıktısı yerel.
    if unsafe { CM_Get_Device_ID_List_SizeW(&mut len, class.as_ptr(), flags) } != CR_SUCCESS {
        return None;
    }
    let mut ids = vec![0u16; len as usize];
    // SAFETY: tampon boyutuyla verilir.
    if unsafe { CM_Get_Device_ID_ListW(class.as_ptr(), ids.as_mut_ptr(), len, flags) } != CR_SUCCESS
    {
        return None;
    }
    ids.split(|&c| c == 0)
        .filter(|id| !id.is_empty())
        .find_map(|id| {
            let id: Vec<u16> = id.iter().copied().chain(Some(0)).collect();
            let mut dev = 0;
            // SAFETY: kimlik NUL sonlu; çıktı yerel.
            let found =
                unsafe { CM_Locate_DevNodeW(&mut dev, id.as_ptr(), CM_LOCATE_DEVNODE_NORMAL) }
                    == CR_SUCCESS;
            (found && devnode_prop(dev, &DEVPKEY_GPU_LUID).map(u64::from_le_bytes) == Some(want))
                .then_some(dev)
        })
}

/// `CM_POWER_DATA.PD_MostRecentPowerState` (@4): 1 = D0, 2..4 = uyuyor. Okunamazsa `false` (sorgulanır).
fn asleep(dev: u32) -> bool {
    devnode_prop::<64>(dev, &DEVPKEY_Device_PowerData).is_some_and(|b| b[4] > 1)
}

/// Seçilen adaptör: hibrit sistemde ayrık GPU, yoksa ilk donanım adaptörü (`pick_adapter`).
struct Gpu {
    adapter: D3DKMT_ADAPTERINFO,
    node_count: u32,
    /// (düğüm, son `RunningTime`); yalnız hiç çalışmış düğümler (sorgu başına ~0,2–0,9 ms)
    nodes: Vec<(u32, i64)>,
    at: Instant,
    reads: u32,
    /// Yalnız hibrit ayrık GPU: güç durumunun okunduğu aygıt düğümü
    dev: Option<u32>,
}

impl Gpu {
    /// (gösterilen adaptör, ikinci donanım adaptörü); hibrit sistemde (ayrık, tümleşik).
    fn open_pair() -> (Option<Self>, Option<Self>) {
        let all = adapters();
        let types: Vec<u32> = all.iter().map(|&(_, t)| t).collect();
        let first = pick_adapter(&types);
        let second = first.and_then(|f| second_adapter(&types, f));
        let mut out = (None, None);
        for (i, (a, kind)) in all.into_iter().enumerate() {
            if Some(i) == first {
                out.0 = Some(Self::new(a, kind));
            } else if Some(i) == second {
                out.1 = Some(Self::new(a, kind));
            } else {
                close(a);
            }
        }
        out
    }

    fn new(adapter: D3DKMT_ADAPTERINFO, kind: u32) -> Self {
        // SAFETY: yapı sıfırlanıp sorgu alanları doldurulur; sonuç yalnız başarıda okunur.
        let node_count = unsafe {
            let mut q: D3DKMT_QUERYSTATISTICS = std::mem::zeroed();
            q.Type = D3DKMT_QUERYSTATISTICS_ADAPTER;
            q.AdapterLuid = adapter.AdapterLuid;
            if D3DKMTQueryStatistics(&q) == 0 {
                q.QueryResult.AdapterInformation.NodeCount
            } else {
                0
            }
        };
        let mut g = Self {
            adapter,
            node_count,
            nodes: Vec::new(),
            at: Instant::now(),
            reads: 0,
            dev: (kind & crate::ADAPTER_HYBRID_DISCRETE != 0)
                .then(|| find_devnode(adapter.AdapterLuid))
                .flatten(),
        };
        g.rescan(); // açılışta uyuyor olsa da bir kez: düğüm listesi boş kalmasın
        g
    }

    fn asleep(&self) -> bool {
        self.dev.is_some_and(asleep)
    }

    fn running(&self, node: u32) -> Option<i64> {
        // SAFETY: yapı sıfırlanır, sorgu alanları doldurulur; sonuç yalnız başarıda okunur.
        unsafe {
            let mut q: D3DKMT_QUERYSTATISTICS = std::mem::zeroed();
            q.Type = D3DKMT_QUERYSTATISTICS_NODE;
            q.AdapterLuid = self.adapter.AdapterLuid;
            q.Anonymous.QueryNode.NodeId = node;
            (D3DKMTQueryStatistics(&q) == 0)
                .then_some(q.QueryResult.NodeInformation.GlobalInformation.RunningTime)
        }
    }

    /// Tüm düğümlere bakar; çalışmış olanları (eski sayaçlarını koruyarak) listeye alır.
    fn rescan(&mut self) {
        let old = std::mem::take(&mut self.nodes);
        self.nodes = (0..self.node_count)
            .filter_map(|n| {
                let now = self.running(n).filter(|&r| r != 0)?;
                let prev = old.iter().find(|(id, _)| *id == n).map_or(now, |&(_, r)| r);
                Some((n, prev))
            })
            .collect();
    }

    /// En yoğun motorun son okumadan bu yana kullanımı %. İlk okumada önceki örnek yok → 0.
    /// `None` = GPU uyuyor, hiçbir sorgu gönderilmedi.
    fn busy(&mut self) -> Option<u32> {
        if self.asleep() {
            self.at = Instant::now();
            return None;
        }
        self.tick();
        let now = Instant::now();
        let dt = now.duration_since(self.at).as_nanos() as f64 / 100.0; // RunningTime birimi: 100 ns
        self.at = now;
        let mut busiest = 0i64;
        for i in 0..self.nodes.len() {
            let (node, prev) = self.nodes[i];
            if let Some(cur) = self.running(node) {
                busiest = busiest.max(cur.wrapping_sub(prev));
                self.nodes[i].1 = cur;
            }
        }
        Some(usage_pct(busiest, dt))
    }

    /// Okuma sayacı: yeni çalışmaya başlayan motorlar (süreç sorguları için de) aralıkla taranır.
    fn tick(&mut self) {
        self.reads += 1;
        if self.reads.is_multiple_of(RESCAN_EVERY) && !self.asleep() {
            self.rescan();
        }
    }

    /// (kullanım %, °C). Uyuyan GPU: %0, sıcaklık yok.
    fn read(&mut self) -> (Option<u32>, Option<i32>) {
        let Some(busy) = self.busy() else {
            return (Some(0), None);
        };
        // SAFETY: çıktı yapısı yerel, boyutuyla verilir; adaptör tutamacı açık.
        let temp = unsafe {
            let mut d: D3DKMT_ADAPTER_PERFDATA = std::mem::zeroed();
            let mut q = D3DKMT_QUERYADAPTERINFO {
                hAdapter: self.adapter.hAdapter,
                Type: KMTQAITYPE_ADAPTERPERFDATA,
                pPrivateDriverData: (&raw mut d).cast(),
                PrivateDriverDataSize: size_of::<D3DKMT_ADAPTER_PERFDATA>() as u32,
            };
            // Temperature: 0,1 °C; 0 = sürücü bildirmiyor
            (D3DKMTQueryAdapterInfo(&mut q) == 0 && d.Temperature != 0)
                .then(|| (d.Temperature as f64 / 10.0).round() as i32)
        };
        (Some(busy), temp)
    }
}

impl Drop for Gpu {
    fn drop(&mut self) {
        close(self.adapter);
    }
}

fn close(a: D3DKMT_ADAPTERINFO) {
    // SAFETY: tutamaç `adapters`'tan alındı, bir kez kapatılır.
    unsafe {
        D3DKMTCloseAdapter(&D3DKMT_CLOSEADAPTER {
            hAdapter: a.hAdapter,
        });
    }
}

/// Tüm adaptörler ve tür bitleri; her tutamaç çağıran tarafından kapatılmalı.
fn adapters() -> Vec<(D3DKMT_ADAPTERINFO, u32)> {
    // SAFETY: yapılar sıfırlanıp belgelenmiş alanları doldurulur; tamponlar boyutlarıyla verilir.
    unsafe {
        let mut infos = [std::mem::zeroed::<D3DKMT_ADAPTERINFO>(); 16];
        let mut e = D3DKMT_ENUMADAPTERS2 {
            NumAdapters: infos.len() as u32,
            pAdapters: infos.as_mut_ptr(),
        };
        if D3DKMTEnumAdapters2(&mut e) != 0 {
            return Vec::new();
        }
        infos[..e.NumAdapters as usize]
            .iter()
            .map(|a| {
                let mut t = D3DKMT_ADAPTERTYPE::default();
                let mut q = D3DKMT_QUERYADAPTERINFO {
                    hAdapter: a.hAdapter,
                    Type: KMTQAITYPE_ADAPTERTYPE,
                    pPrivateDriverData: (&raw mut t).cast(),
                    PrivateDriverDataSize: size_of::<D3DKMT_ADAPTERTYPE>() as u32,
                };
                // sorgu başarısızsa yazılım aygıtı say (seçilmesin)
                let kind = if D3DKMTQueryAdapterInfo(&mut q) == 0 {
                    t.Anonymous.Value
                } else {
                    ADAPTER_SOFTWARE
                };
                (*a, kind)
            })
            .collect()
    }
}

// ---------------- Süreç başına GPU (ADR-0089) ----------------

/// Süreç tutamacı; `Drop` kapatır.
struct Process(HANDLE);

impl Process {
    /// `QUERY_INFORMATION` reddedilirse `LIMITED`: başka kullanıcının / korumalı süreçler yine açılamayabilir.
    fn open(pid: u32) -> Option<Self> {
        [PROCESS_QUERY_INFORMATION, PROCESS_QUERY_LIMITED_INFORMATION]
            .into_iter()
            .find_map(|access| {
                // SAFETY: yalnız sorgu hakkı; tutamaç `Drop`'ta kapanır.
                let h = unsafe { OpenProcess(access, 0, pid) };
                (!h.is_null()).then_some(Self(h))
            })
    }
}

impl Drop for Process {
    fn drop(&mut self) {
        // SAFETY: `open`'da alınan geçerli tutamaç, bir kez kapatılır.
        unsafe { CloseHandle(self.0) };
    }
}

/// Bir sürecin önceki örneği: (adaptör, düğüm) başına `RunningTime`. `process` yok: açılamadı, yeniden
/// denenmez.
struct Seen {
    process: Option<Process>,
    last: Vec<(usize, u32, i64)>,
}

/// Yalnız ikinci adaptör (hibritte tümleşik), Canlı grafiği için; ana adaptör açılmaz, uyandırılmaz.
pub struct SecondGpu(Gpu);

impl SecondGpu {
    pub fn open() -> Option<Self> {
        let all = adapters();
        let types: Vec<u32> = all.iter().map(|&(_, t)| t).collect();
        let second = pick_adapter(&types).and_then(|f| second_adapter(&types, f));
        let mut out = None;
        for (i, (a, kind)) in all.into_iter().enumerate() {
            if Some(i) == second {
                out = Some(Self(Gpu::new(a, kind)));
            } else {
                close(a);
            }
        }
        out
    }

    /// Son okumadan bu yana kullanım %; ilk okuma 0.
    pub fn read(&mut self) -> Option<u32> {
        self.0.busy()
    }
}

/// Bir örnek: kullanım süreçte 0,01 % biriminde, toplamda %.
pub struct GpuSample {
    /// Adaptör başına en yoğun motor; sıra `Reading::gpu_pct`, `gpu2_pct` ile aynı.
    pub totals: Vec<u32>,
    /// `None` = süreç açılamadı ya da sorgulanamadı.
    pub procs: HashMap<(u32, i64), Option<u16>>,
}

/// Süreçler sekmesinin GPU sütunu: hibrit sistemde süreçlerin çoğu tümleşik GPU'da çalıştığı için iki
/// adaptör de; değer en yoğun motor (Görev Yöneticisi'nin tanımı).
pub struct ProcGpu {
    gpus: Vec<Gpu>,
    seen: HashMap<(u32, i64), Seen>,
    at: Instant,
    /// Ana adaptörün son dışarıdan gelen toplamı; sorgulanmadığı sürece sayaç tabanı eskir
    borrowed: Option<u32>,
}

impl ProcGpu {
    pub fn open() -> Option<Self> {
        let (first, second) = Gpu::open_pair();
        let gpus: Vec<Gpu> = first.into_iter().chain(second).collect();
        (!gpus.is_empty()).then(|| Self {
            gpus,
            seen: HashMap::new(),
            at: Instant::now(),
            borrowed: None,
        })
    }

    fn running(&self, process: HANDLE, gpu: &Gpu, node: u32) -> Option<i64> {
        // SAFETY: yapı sıfırlanır, sorgu alanları doldurulur; sonuç yalnız başarıda okunur.
        unsafe {
            let mut q: D3DKMT_QUERYSTATISTICS = std::mem::zeroed();
            q.Type = D3DKMT_QUERYSTATISTICS_PROCESS_NODE;
            q.AdapterLuid = gpu.adapter.AdapterLuid;
            q.hProcess = process;
            q.Anonymous.QueryProcessNode.NodeId = node;
            (D3DKMTQueryStatistics(&q) == 0)
                .then_some(q.QueryResult.ProcessNodeInformation.RunningTime)
        }
    }

    /// `(pid, başlangıç zamanı)` listesini örnekler. Listede olmayan süreçlerin tutamaçları kapanır.
    /// İlk örnek 0'dır. `primary`: ana adaptörün toplamı başka yerden (tray) biliniyorsa sorgulanmaz;
    /// uyuyan ayrık GPU'nun sorgusu ~65 ms ve örnek başına ~2 ms CPU tutar.
    pub fn sample(
        &mut self,
        procs: impl Iterator<Item = (u32, i64)>,
        primary: Option<u32>,
    ) -> GpuSample {
        let totals = self
            .gpus
            .iter_mut()
            .enumerate()
            .map(|(i, g)| match primary.filter(|_| i == 0) {
                Some(v) => {
                    g.tick();
                    self.borrowed = Some(v);
                    v
                }
                // Dışarıdan değer kesilince ilk kendi okuması uzun aralığın ortalaması olur:
                // tabanı yenile, o turda son bilineni göster
                None => {
                    let own = g.busy().unwrap_or(0);
                    self.borrowed.take_if(|_| i == 0).unwrap_or(own)
                }
            })
            .collect();
        let now = Instant::now();
        let elapsed = now.duration_since(self.at).as_nanos() as f64 / 100.0;
        self.at = now;
        let mut old = std::mem::take(&mut self.seen);
        let mut out = HashMap::new();
        // Uyuyan GPU'da süreç çalışamaz: sorgulamak onu yalnız uyandırır
        let awake: Vec<bool> = self.gpus.iter().map(|g| !g.asleep()).collect();
        for key in procs {
            let mut seen = old.remove(&key).unwrap_or_else(|| Seen {
                process: Process::open(key.0),
                last: Vec::new(),
            });
            let value = seen.process.as_ref().map(|p| p.0).and_then(|h| {
                let cur: Vec<(usize, u32, i64)> = self
                    .gpus
                    .iter()
                    .enumerate()
                    .filter(|&(i, _)| awake[i])
                    .flat_map(|(i, g)| g.nodes.iter().map(move |&(node, _)| (i, g, node)))
                    .filter_map(|(i, g, node)| Some((i, node, self.running(h, g, node)?)))
                    .collect();
                let busiest = cur
                    .iter()
                    .filter_map(|&(i, node, t)| {
                        let &(.., prev) = seen.last.iter().find(|l| (l.0, l.1) == (i, node))?;
                        Some(t.wrapping_sub(prev))
                    })
                    .max()
                    .unwrap_or(0);
                // Açıldı ama hiçbir düğüm sorgulanamadıysa (kısıtlı tutamaç) değer bilinmiyor
                let failed = cur.is_empty()
                    && self
                        .gpus
                        .iter()
                        .zip(&awake)
                        .any(|(g, &a)| a && !g.nodes.is_empty());
                seen.last = cur;
                let pct = if elapsed > 0.0 {
                    (10_000.0 * busiest.max(0) as f64 / elapsed).min(10_000.0)
                } else {
                    0.0
                };
                (!failed).then(|| pct.round() as u16)
            });
            out.insert(key, value);
            self.seen.insert(key, seen);
        }
        GpuSample { totals, procs: out }
    }
}

// ---------------- Disk aktif süresi ve sıcaklığı ----------------

/// Bakılan en çok fiziksel disk (`\\.\PhysicalDrive0..`).
const MAX_DISKS: u32 = 8;

/// `\\.\PhysicalDriveN` üzerinde tek bir sorgu; çıkışın dolu boyu. Tutamaç çağrı süresince açık (erişim 0:
/// yükseltme gerekmez, diski uyandırmaz): saklanırsa Windows "Güvenle kaldır"ı reddeder.
fn disk_ioctl(n: u32, code: u32, input: &[u8], out: &mut [u8]) -> Option<usize> {
    let mut ret = 0u32;
    // SAFETY: dizge NUL sonlu; giriş / çıkış tamponları boyutlarıyla veriliyor; açılan tutamaç burada kapanır.
    let ok = unsafe {
        let h = CreateFileW(
            wide(&format!(r"\\.\PhysicalDrive{n}")).as_ptr(),
            0,
            FILE_SHARE_READ | FILE_SHARE_WRITE,
            ptr::null(),
            OPEN_EXISTING,
            0,
            ptr::null_mut(),
        );
        if h == INVALID_HANDLE_VALUE {
            return None;
        }
        let ok = DeviceIoControl(
            h,
            code,
            input.as_ptr().cast(),
            input.len() as u32,
            out.as_mut_ptr().cast(),
            out.len() as u32,
            &mut ret,
            ptr::null_mut(),
        );
        CloseHandle(h);
        ok
    };
    (ok != 0).then_some(ret as usize)
}

/// `(IdleTime, QueryTime)`, 100 ns.
fn disk_times(n: u32) -> Option<(i64, i64)> {
    let mut out = [0u8; size_of::<DISK_PERFORMANCE>()];
    disk_ioctl(n, IOCTL_DISK_PERFORMANCE, &[], &mut out)?;
    // SAFETY: tampon yapının boyunda; düz veri, hizasız okunur.
    let p = unsafe { ptr::read_unaligned(out.as_ptr().cast::<DISK_PERFORMANCE>()) };
    Some((p.IdleTime, p.QueryTime))
}

/// En sıcak disk; sıcaklık bildirmeyen diskler (USB, sanal) atlanır.
fn disk_c() -> Option<i32> {
    let query = STORAGE_PROPERTY_QUERY {
        PropertyId: StorageDeviceTemperatureProperty,
        QueryType: PropertyStandardQuery,
        AdditionalParameters: [0],
    };
    // SAFETY: düz veri yapısının baytları, yalnız okunur; dilim `query` yaşarken kullanılır.
    let input = unsafe {
        std::slice::from_raw_parts(
            (&raw const query).cast::<u8>(),
            size_of::<STORAGE_PROPERTY_QUERY>(),
        )
    };
    (0..MAX_DISKS)
        .filter_map(|n| {
            let mut out = [0u8; 512];
            let len = disk_ioctl(n, IOCTL_STORAGE_QUERY_PROPERTY, input, &mut out)?;
            parse_disk_temp(&out[..len])
        })
        .max()
}

// ---------------- CPU sıcaklığı: ACPI termal bölge (PDH; ADR-0033 istisnası) ----------------

struct Thermal {
    query: HANDLE,
    counter: HANDLE,
    /// Sayaç dizisi tamponu (u64 → 8 bayt hizalı), yeniden kullanılır.
    buf: Vec<u64>,
}

impl Thermal {
    fn open() -> Option<Self> {
        let (mut query, mut counter) = (ptr::null_mut(), ptr::null_mut());
        // SAFETY: çıktı işaretçileri yerel; yol NUL sonlu. Başarısızlıkta açılan sorgu kapatılır.
        unsafe {
            if PdhOpenQueryW(ptr::null(), 0, &mut query) != 0 {
                return None;
            }
            let path = wide(r"\Thermal Zone Information(*)\Temperature");
            if PdhAddEnglishCounterW(query, path.as_ptr(), 0, &mut counter) != 0 {
                PdhCloseQuery(query);
                return None;
            }
        }
        Some(Self {
            query,
            counter,
            buf: Vec::new(),
        })
    }

    /// En sıcak bölge (°C).
    fn read(&mut self) -> Option<i32> {
        // SAFETY: query / counter `open`'da alındı. Tampon bayt boyutuyla verilir; PDH_MORE_DATA'da
        // istenen boyuta büyütülüp yeniden denenir. Öğeler tamponun başında, 8 bayt hizalı.
        unsafe {
            if PdhCollectQueryData(self.query) != 0 {
                return None;
            }
            let (mut size, mut count) = ((self.buf.len() * 8) as u32, 0u32);
            let mut st = PdhGetFormattedCounterArrayW(
                self.counter,
                PDH_FMT_DOUBLE,
                &mut size,
                &mut count,
                self.buf.as_mut_ptr().cast(),
            );
            if st == PDH_MORE_DATA {
                self.buf.resize((size as usize).div_ceil(8), 0);
                size = (self.buf.len() * 8) as u32;
                st = PdhGetFormattedCounterArrayW(
                    self.counter,
                    PDH_FMT_DOUBLE,
                    &mut size,
                    &mut count,
                    self.buf.as_mut_ptr().cast(),
                );
            }
            if st != 0 {
                return None;
            }
            let items = std::slice::from_raw_parts(
                self.buf.as_ptr().cast::<PDH_FMT_COUNTERVALUE_ITEM_W>(),
                count as usize,
            );
            items
                .iter()
                .filter(|i| i.FmtValue.CStatus == 0)
                .filter_map(|i| kelvin_to_c(i.FmtValue.Anonymous.doubleValue))
                .max()
        }
    }
}

impl Drop for Thermal {
    fn drop(&mut self) {
        // SAFETY: sorgu bu nesneye ait; sayaç sorguyla birlikte kapanır.
        unsafe { PdhCloseQuery(self.query) };
    }
}

// ---------------- CPU sıcaklığı: servisin PawnIO okuması (ACPI termal bölge yoksa; ADR-0061) ----------------

/// `lowmon-svc` (`cputemp.rs`) yazar: [tick ms: u64][°C: f32]; kullanıcılara salt okunur.
const SVC_NAME: &str = r"Global\LowMonitorCpuTemp";
/// Servis yalnız bu olay kurulunca okur: burası çağrılmadıkça (gösterge kapalı, ACPI var) IOCTL yok.
const SVC_REQ_NAME: &str = r"Global\LowMonitorCpuTempReq";

/// Yeni değer ister ve son yazılan CPU °C'yi döner; servis kapalı / PawnIO yok / değer bayatsa `None`
/// (ilk çağrıda da: değer servisin sonraki örneğinde gelir). Nesneler her okumada açılıp kapanır.
fn svc_cpu_c() -> Option<i32> {
    // SAFETY: adlar NUL sonlu; olay yalnız kurulup kapatılır. Görünüm salt okunur ve 16 bayt (servis bu boyla oluşturur), yalnız bu
    // blokta okunur, sonra görünüm ve tutamaç kapatılır.
    unsafe {
        let req = OpenEventW(EVENT_MODIFY_STATE, 0, wide(SVC_REQ_NAME).as_ptr());
        if req.is_null() {
            return None;
        }
        SetEvent(req);
        CloseHandle(req);
        let h = OpenFileMappingW(FILE_MAP_READ, 0, wide(SVC_NAME).as_ptr());
        if h.is_null() {
            return None;
        }
        let view = MapViewOfFile(h, FILE_MAP_READ, 0, 0, 16);
        let out = (!view.Value.is_null()).then(|| {
            let p = view.Value.cast::<u8>();
            let tick = ptr::read_volatile(p.cast::<u64>());
            let c = ptr::read_volatile(p.add(8).cast::<f32>());
            UnmapViewOfFile(view);
            svc_value(tick, c, GetTickCount64())
        });
        CloseHandle(h);
        out.flatten()
    }
}

// ---------------- CPU sıcaklığı: HWiNFO paylaşılan belleği (ACPI ve PawnIO yoksa; ADR-0048) ----------------

/// HWiNFO "Shared Memory Support" açıkken oluşturduğu bellek.
const HW_NAME: &str = r"Global\HWiNFO_SENS_SM2";

/// Açık tutamaç tutmaz: bellek her okumada açılıp kapanır, HWiNFO kapanınca eski değer ekranda kalmaz.
struct Hwinfo {
    /// Bulunan satır (öğe sırası, etiket); tutmazsa yeniden aranır.
    found: Option<(usize, usize)>,
}

impl Hwinfo {
    /// CPU °C; HWiNFO kapalı / paylaşılan bellek kapalı / satır yoksa `None`. Yükseltme gerekmez.
    fn read(&mut self) -> Option<i32> {
        let name = wide(HW_NAME);
        // SAFETY: ad NUL sonlu; görünüm salt okunur. Dilim boyu `VirtualQuery`'nin verdiği eşlenen
        // bölgeyle sınırlı (başlıktaki boyutlara güvenilmez); dilim yalnız bu blokta yaşar, sonra görünüm
        // ve tutamaç kapatılır.
        // shortcut: HWiNFO'nun `Global\HWiNFO_SM2_MUTEX`'i alınmıyor; yarım yazılmış değer aralık süzgecine
        // takılır ya da sonraki okumada düzelir. Titrek değer görülürse mutex'e geç.
        unsafe {
            let h = OpenFileMappingW(FILE_MAP_READ, 0, name.as_ptr());
            if h.is_null() {
                return None;
            }
            let view = MapViewOfFile(h, FILE_MAP_READ, 0, 0, 0);
            let out = if view.Value.is_null() {
                None
            } else {
                let mut mbi: MEMORY_BASIC_INFORMATION = std::mem::zeroed();
                let n = if VirtualQuery(view.Value, &mut mbi, size_of::<MEMORY_BASIC_INFORMATION>())
                    != 0
                {
                    mbi.RegionSize
                } else {
                    0
                };
                let bytes = std::slice::from_raw_parts(view.Value.cast::<u8>(), n);
                let c = hwinfo_cpu_c(bytes, &mut self.found);
                UnmapViewOfFile(view);
                c
            };
            CloseHandle(h);
            out
        }
    }
}

// ---------------- Hepsi ----------------

/// Disk sıcaklığı bu kadar okumada bir yenilenir: sorgu ~5 ms bekletir (aygıt G/Ç), değer yavaş değişir.
const DISK_EVERY: u32 = 15;
/// İkinci GPU'nun sorgusu pahalı: bu kadar okumada bir (≈ 4 s; taskbar'da gösterilir, ADR-0098).
/// `RunningTime` birikimli olduğu için değer aradaki ortalamadır, kayıp yok.
const GPU2_EVERY: u32 = 2;

/// Açık kaynaklar; `Send` değil (tek iş parçacığında kurulup okunur).
pub struct Sensors {
    gpu: Option<Gpu>,
    gpu2: Option<Gpu>,
    /// İkinci GPU'nun son örneği
    gpu2_pct: Option<u32>,
    disk_temp: bool,
    thermal: Option<Thermal>,
    /// CPU °C okunsun mu (ACPI termal bölge değer vermezse servisin PawnIO okuması)
    cpu_temp: bool,
    /// Disk başına son `(IdleTime, QueryTime)`; `None` = disk % kapalı
    disk_times: Option<[Option<(i64, i64)>; MAX_DISKS as usize]>,
    /// İkisi de değer vermezse CPU °C kaynağı
    hwinfo: Option<Hwinfo>,
    disk_c: Option<i32>,
    reads: u32,
}

impl Sensors {
    /// Seçilen kaynakları açar; açılamayan kaynak sessizce `None` kalır (`Reading` alanı `None`).
    /// PDH açılışı ~0,3 s sürer: arayüz iş parçacığında çağrılmaz.
    pub fn open(s: Sources) -> Self {
        let (gpu, gpu2) = if s.gpu {
            Gpu::open_pair()
        } else {
            (None, None)
        };
        Self {
            gpu,
            gpu2,
            gpu2_pct: None,
            disk_temp: s.disk_temp,
            thermal: s.cpu_temp.then(Thermal::open).flatten(),
            cpu_temp: s.cpu_temp,
            hwinfo: s.cpu_temp.then_some(Hwinfo { found: None }),
            disk_c: None,
            disk_times: s.disk_pct.then_some([None; MAX_DISKS as usize]),
            reads: 0,
        }
    }

    /// En meşgul diskin aktif süresi; ilk okumada önceki örnek yok → `None`.
    fn disk_pct(&mut self) -> Option<u32> {
        let prev = self.disk_times.as_mut()?;
        (0..MAX_DISKS)
            .zip(prev)
            .filter_map(|(n, p)| {
                let cur = disk_times(n);
                let pct = p.zip(cur).and_then(|(p, c)| busy_pct(p, c));
                *p = cur;
                pct
            })
            .max()
    }

    /// Bir okuma (~1 ms; disk yenilenen okumada ~5 ms daha bekler): arayüz iş parçacığında çağrılmaz.
    pub fn read(&mut self) -> Reading {
        if self.reads.is_multiple_of(DISK_EVERY) {
            self.disk_c = self.disk_temp.then(disk_c).flatten();
        }
        self.reads = self.reads.wrapping_add(1);
        let (gpu_pct, gpu_c) = self.gpu.as_mut().map_or((None, None), Gpu::read);
        if let Some(g) = &mut self.gpu2 {
            if self.reads.is_multiple_of(GPU2_EVERY) {
                self.gpu2_pct = Some(g.busy().unwrap_or(0));
            } else {
                g.tick(); // yeni motor taraması aynı aralıkta kalsın
            }
        }
        Reading {
            gpu_pct,
            gpu_c,
            gpu2_pct: self.gpu2_pct,
            cpu_c: self
                .thermal
                .as_mut()
                .and_then(Thermal::read)
                .or_else(|| self.cpu_temp.then(svc_cpu_c).flatten())
                .or_else(|| self.hwinfo.as_mut().and_then(Hwinfo::read)),
            disk_c: self.disk_c,
            disk_pct: self.disk_pct(),
        }
    }
}

/// GPU kartındaki iki serinin adı: hibrit sistemde "ayrık / tümleşik" (`true`), aksi halde numaralı.
pub fn hybrid() -> bool {
    adapters().into_iter().fold(false, |found, (a, t)| {
        close(a);
        found || t & crate::ADAPTER_HYBRID_DISCRETE != 0
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Hibrit sistemde ayrık GPU'nun aygıt düğümü bulunur ve güç durumu okunur; başka sistemde boş geçer.
    #[test]
    fn discrete_power_state_readable() {
        for (a, kind) in adapters() {
            if kind & crate::ADAPTER_HYBRID_DISCRETE != 0 {
                let dev = find_devnode(a.AdapterLuid).expect("aygıt düğümü");
                let data = devnode_prop::<64>(dev, &DEVPKEY_Device_PowerData).expect("güç verisi");
                assert!((1..=4).contains(&data[4]), "güç durumu {}", data[4]);
            }
            close(a);
        }
    }
}
