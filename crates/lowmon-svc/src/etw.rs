//! ETW gerçek zamanlı oturum (ADR-0037, ADR-0095): aç, sağlayıcıyı olay kimliğiyle süz, kendi thread'inde tüket.
use crate::security::wide;
use std::{mem::size_of, ptr, thread::JoinHandle};
use windows_sys::{
    Win32::{Foundation::ERROR_ALREADY_EXISTS, System::Diagnostics::Etw::*},
    core::GUID,
};

/// Oturum tanımı. Tamponlar küçük tutulur: varsayılan çekirdek başına tampon belleği şişirir.
pub struct Spec {
    pub name: &'static str,
    pub provider: GUID,
    pub keyword: u64,
    /// Yalnız bu olay kimlikleri.
    pub ids: &'static [u16],
    pub buffer_kb: u32,
    pub min_buffers: u32,
    pub max_buffers: u32,
}

/// Açık oturum; düşünce oturum durur, tüketici thread biter.
pub struct Session {
    name: &'static str,
    thread: Option<JoinHandle<()>>,
}

pub type Callback = unsafe extern "system" fn(*mut EVENT_RECORD);

/// `EVENT_TRACE_PROPERTIES` + oturum adı tek tamponda (u64: hizalama).
fn props(spec: &Spec) -> Vec<u64> {
    let name = wide(spec.name);
    let total = size_of::<EVENT_TRACE_PROPERTIES>() + name.len() * 2;
    let mut buf = vec![0u64; total.div_ceil(8)];
    let p = buf.as_mut_ptr().cast::<EVENT_TRACE_PROPERTIES>();
    // SAFETY: buf en az `total` bayt, u64 hizalı, sıfırlı (yapı için geçerli); ad yapının hemen arkasına sığar.
    unsafe {
        (*p).Wnode.BufferSize = total as u32;
        (*p).Wnode.Flags = WNODE_FLAG_TRACED_GUID;
        (*p).Wnode.ClientContext = 1; // QPC
        (*p).LogFileMode = EVENT_TRACE_REAL_TIME_MODE;
        (*p).FlushTimer = 1; // s: gecikme ≤ ~1 s
        (*p).BufferSize = spec.buffer_kb;
        (*p).MinimumBuffers = spec.min_buffers;
        (*p).MaximumBuffers = spec.max_buffers;
        (*p).LoggerNameOffset = size_of::<EVENT_TRACE_PROPERTIES>() as u32;
    }
    buf
}

fn stop(name: &str, mut p: Vec<u64>) {
    let name = wide(name);
    // SAFETY: p geçerli özellik tamponu; ad NUL sonlu. Oturum yoksa hata döner, yok sayılır.
    unsafe {
        ControlTraceW(
            CONTROLTRACE_HANDLE { Value: 0 },
            name.as_ptr(),
            p.as_mut_ptr().cast(),
            EVENT_TRACE_CONTROL_STOP,
        );
    }
}

/// Oturumu açar; `ctx` callback'te `UserContext`'tir ve oturum bitince düşer. Hata = Win32 kodu (5: yetki yok).
pub fn start<T: Send + 'static>(
    spec: &Spec,
    callback: Callback,
    ctx: Box<T>,
) -> Result<Session, u32> {
    let name = wide(spec.name);
    let mut h = CONTROLTRACE_HANDLE { Value: 0 };
    let mut p = props(spec);
    // SAFETY: h, p, name çağrı boyunca canlı.
    let mut r = unsafe { StartTraceW(&mut h, name.as_ptr(), p.as_mut_ptr().cast()) };
    if r == ERROR_ALREADY_EXISTS {
        stop(spec.name, props(spec)); // önceki çalıştırmadan (çökme) kalan oturum
        p = props(spec);
        // SAFETY: aynı.
        r = unsafe { StartTraceW(&mut h, name.as_ptr(), p.as_mut_ptr().cast()) };
    }
    if r != 0 {
        return Err(r);
    }
    // EVENT_FILTER_EVENT_ID: { FilterIn: u8 = 1, Reserved: u8, Count: u16, Events: [u16; Count] }
    let mut ids = vec![1u16, spec.ids.len() as u16];
    ids.extend_from_slice(spec.ids);
    let mut filter = EVENT_FILTER_DESCRIPTOR {
        Ptr: ids.as_ptr() as u64,
        Size: size_of_val(ids.as_slice()) as u32,
        Type: EVENT_FILTER_TYPE_EVENT_ID,
    };
    let params = ENABLE_TRACE_PARAMETERS {
        Version: ENABLE_TRACE_PARAMETERS_VERSION_2,
        EnableProperty: 0,
        ControlFlags: 0,
        SourceId: GUID::from_u128(0),
        EnableFilterDesc: &mut filter,
        FilterDescCount: 1,
    };
    // SAFETY: oturum açık; params/filter/ids çağrı boyunca canlı.
    let r = unsafe {
        EnableTraceEx2(
            h,
            &spec.provider,
            EVENT_CONTROL_CODE_ENABLE_PROVIDER,
            TRACE_LEVEL_INFORMATION as u8,
            spec.keyword,
            0,
            0,
            &params,
        )
    };
    if r != 0 {
        stop(spec.name, props(spec));
        return Err(r);
    }
    let session_name = spec.name;
    let ctx = Box::into_raw(ctx) as usize;
    let thread = std::thread::Builder::new()
        .name(session_name.into())
        .spawn(move || consume::<T>(session_name, callback, ctx))
        .map_err(|_| {
            stop(spec.name, props(spec));
            1u32
        })?;
    Ok(Session {
        name: session_name,
        thread: Some(thread),
    })
}

/// Oturum durana kadar bloklar; sonra durumu serbest bırakır.
fn consume<T>(name: &str, callback: Callback, ctx: usize) {
    let mut name = wide(name);
    // SAFETY: sıfırlı EVENT_TRACE_LOGFILEW geçerli (işaretçiler null, callback'ler None).
    let mut lf: EVENT_TRACE_LOGFILEW = unsafe { std::mem::zeroed() };
    lf.LoggerName = name.as_mut_ptr();
    lf.Anonymous1.ProcessTraceMode = PROCESS_TRACE_MODE_REAL_TIME | PROCESS_TRACE_MODE_EVENT_RECORD;
    lf.Anonymous2.EventRecordCallback = Some(callback);
    lf.Context = ctx as *mut _;
    // SAFETY: lf ve name ProcessTrace dönene kadar canlı; callback yalnız bu thread'de çağrılır.
    unsafe {
        let t = OpenTraceW(&mut lf);
        if t.Value != u64::MAX {
            ProcessTrace(&t, 1, ptr::null(), ptr::null());
            CloseTrace(t);
        }
        drop(Box::from_raw(ctx as *mut T));
    }
}

/// Olay kimliği, bağlam ve veri.
///
/// # Safety
/// `e` ETW callback'ine verilen kayıt, `T` oturumu açarken verilen bağlam türü olmalı; dönen başvurular
/// callback süresince geçerlidir.
pub unsafe fn record<'a, T>(e: *mut EVENT_RECORD) -> (u16, &'a mut T, &'a [u8]) {
    // SAFETY: çağıranın sözü; UserData UserDataLength bayt, bağlamı yalnız tüketici thread kullanır.
    unsafe {
        let e = &*e;
        let data: &[u8] = if e.UserData.is_null() {
            &[]
        } else {
            std::slice::from_raw_parts(e.UserData.cast(), e.UserDataLength as usize)
        };
        (
            e.EventHeader.EventDescriptor.Id,
            &mut *(e.UserContext as *mut T),
            data,
        )
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        let spec = Spec {
            name: self.name,
            provider: GUID::from_u128(0),
            keyword: 0,
            ids: &[],
            buffer_kb: 0,
            min_buffers: 0,
            max_buffers: 0,
        };
        stop(self.name, props(&spec));
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}
