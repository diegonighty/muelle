//! The object that offers files that are not on this computer.

use std::{
    io::{self, SeekFrom},
    mem::{ManuallyDrop, size_of},
    os::windows::ffi::OsStrExt,
    path::Path,
    ptr,
    sync::{
        Arc, Mutex, OnceLock, PoisonError,
        atomic::{AtomicBool, Ordering},
    },
    time::{SystemTime, UNIX_EPOCH},
};

use windows::{
    Win32::{
        Foundation::{
            DATA_S_SAMEFORMATETC, DV_E_FORMATETC, DV_E_LINDEX, E_FAIL, E_NOTIMPL, E_POINTER,
            ERROR_FILENAME_EXCED_RANGE, FILETIME, GlobalFree, OLE_E_ADVISENOTSUPPORTED, S_FALSE,
            S_OK, STG_E_ACCESSDENIED, STG_E_INVALIDFUNCTION,
        },
        Storage::FileSystem::{FILE_ATTRIBUTE_DIRECTORY, FILE_ATTRIBUTE_NORMAL},
        System::{
            Com::{
                DATADIR_GET, DVASPECT_CONTENT, FORMATETC, IAdviseSink, IBindCtx, IDataObject,
                IDataObject_Impl, IEnumFORMATETC, IEnumSTATDATA, ISequentialStream_Impl, IStream,
                IStream_Impl, LOCKTYPE, STATFLAG, STATSTG, STGC, STGMEDIUM, STGMEDIUM_0,
                STGTY_STREAM, STREAM_SEEK, STREAM_SEEK_CUR, STREAM_SEEK_END, STREAM_SEEK_SET,
                TYMED_HGLOBAL, TYMED_ISTREAM,
            },
            DataExchange::RegisterClipboardFormatW,
            Memory::{GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalUnlock},
            Ole::DROPEFFECT_COPY,
        },
        UI::Shell::{
            CFSTR_FILECONTENTS, CFSTR_FILEDESCRIPTORW, CFSTR_PREFERREDDROPEFFECT, FD_ATTRIBUTES,
            FD_FILESIZE, FD_PROGRESSUI, FD_UNICODE, FD_WRITESTIME, FILEDESCRIPTORW,
            IDataObjectAsyncCapability, IDataObjectAsyncCapability_Impl, SHCreateStdEnumFmtEtc,
        },
    },
    core::{BOOL, HRESULT, PCWSTR, Ref, Result, implement},
};

use crate::{Contents, Item, Kind, Source};

/// Between the first day of Windows, in 1601, and the one of Unix.
const EPOCH_DIFFERENCE_SECS: u64 = 11_644_473_600;
const TICKS_PER_SEC: u64 = 10_000_000;

struct Formats {
    descriptor: u16,
    contents: u16,
    effect: u16,
}

impl Formats {
    fn get() -> &'static Self {
        static FORMATS: OnceLock<Formats> = OnceLock::new();
        #[expect(
            clippy::cast_possible_truncation,
            reason = "registered formats are below 0x10000"
        )]
        // SAFETY: the names are constants that end in zero.
        let register = |name: PCWSTR| unsafe { RegisterClipboardFormatW(name) } as u16;
        FORMATS.get_or_init(|| Self {
            descriptor: register(CFSTR_FILEDESCRIPTORW),
            contents: register(CFSTR_FILECONTENTS),
            effect: register(CFSTR_PREFERREDDROPEFFECT),
        })
    }
}

/// It must stay in its apartment, so that calls from other programs arrive in
/// threads that can wait. That is why it is not agile.
#[implement(IDataObject, IDataObjectAsyncCapability, Agile = false)]
pub(super) struct VirtualFiles {
    source: Arc<dyn Source>,
    items: Mutex<Option<Arc<[Item]>>>,
    busy: AtomicBool,
}

impl VirtualFiles {
    pub(super) fn new(source: Arc<dyn Source>) -> Self {
        Self {
            source,
            items: Mutex::default(),
            busy: AtomicBool::new(false),
        }
    }

    fn items(&self) -> Result<Arc<[Item]>> {
        let mut items = self.items.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(items) = &*items {
            return Ok(Arc::clone(items));
        }
        let listed: Arc<[Item]> = self.source.items()?.into();
        *items = Some(Arc::clone(&listed));
        Ok(listed)
    }

    fn stream(&self, index: i32) -> Result<IStream> {
        // Some programs ask for -1 when there is only one file.
        let index = usize::try_from(index).unwrap_or(0);
        match self.items()?.get(index).map(|item| item.kind) {
            Some(Kind::File { size, .. }) => Ok(ContentsStream {
                contents: Mutex::new(self.source.open(index)?),
                size,
            }
            .into()),
            _ => Err(DV_E_LINDEX.into()),
        }
    }
}

fn format(clipboard: u16, medium: windows::Win32::System::Com::TYMED) -> FORMATETC {
    FORMATETC {
        cfFormat: clipboard,
        ptd: ptr::null_mut(),
        dwAspect: DVASPECT_CONTENT.0,
        lindex: -1,
        tymed: medium.0.cast_unsigned(),
    }
}

fn formats() -> [FORMATETC; 3] {
    let formats = Formats::get();
    [
        format(formats.descriptor, TYMED_HGLOBAL),
        format(formats.contents, TYMED_ISTREAM),
        format(formats.effect, TYMED_HGLOBAL),
    ]
}

fn is_offered(wanted: &FORMATETC) -> bool {
    formats().iter().any(|offered| {
        offered.cfFormat == wanted.cfFormat
            && offered.tymed & wanted.tymed != 0
            && offered.dwAspect == wanted.dwAspect
    })
}

impl IDataObject_Impl for VirtualFiles_Impl {
    fn GetData(&self, format: *const FORMATETC) -> Result<STGMEDIUM> {
        // SAFETY: the caller passes a valid pointer or null.
        let wanted = unsafe { format.as_ref() }.ok_or(E_POINTER)?;
        if !is_offered(wanted) {
            return Err(DV_E_FORMATETC.into());
        }
        let formats = Formats::get();
        if wanted.cfFormat == formats.descriptor {
            memory(&descriptors(&self.items()?)?)
        } else if wanted.cfFormat == formats.contents {
            Ok(STGMEDIUM {
                tymed: TYMED_ISTREAM.0.cast_unsigned(),
                u: STGMEDIUM_0 {
                    pstm: ManuallyDrop::new(Some(self.stream(wanted.lindex)?)),
                },
                pUnkForRelease: ManuallyDrop::new(None),
            })
        } else {
            memory(&DROPEFFECT_COPY.0.to_ne_bytes())
        }
    }

    fn GetDataHere(&self, _: *const FORMATETC, _: *mut STGMEDIUM) -> Result<()> {
        Err(E_NOTIMPL.into())
    }

    fn QueryGetData(&self, format: *const FORMATETC) -> HRESULT {
        // SAFETY: the caller passes a valid pointer or null.
        match unsafe { format.as_ref() } {
            Some(wanted) if is_offered(wanted) => S_OK,
            Some(_) => DV_E_FORMATETC,
            None => E_POINTER,
        }
    }

    fn GetCanonicalFormatEtc(&self, _: *const FORMATETC, output: *mut FORMATETC) -> HRESULT {
        // SAFETY: the caller passes a valid pointer or null.
        if let Some(output) = unsafe { output.as_mut() } {
            output.ptd = ptr::null_mut();
        }
        DATA_S_SAMEFORMATETC
    }

    fn SetData(&self, _: *const FORMATETC, _: *const STGMEDIUM, _: BOOL) -> Result<()> {
        Err(E_NOTIMPL.into())
    }

    fn EnumFormatEtc(&self, direction: u32) -> Result<IEnumFORMATETC> {
        if direction != DATADIR_GET.0.cast_unsigned() {
            return Err(E_NOTIMPL.into());
        }
        // SAFETY: the formats are copied by the call.
        unsafe { SHCreateStdEnumFmtEtc(&formats()) }
    }

    fn DAdvise(&self, _: *const FORMATETC, _: u32, _: Ref<IAdviseSink>) -> Result<u32> {
        Err(OLE_E_ADVISENOTSUPPORTED.into())
    }

    fn DUnadvise(&self, _: u32) -> Result<()> {
        Err(OLE_E_ADVISENOTSUPPORTED.into())
    }

    fn EnumDAdvise(&self) -> Result<IEnumSTATDATA> {
        Err(OLE_E_ADVISENOTSUPPORTED.into())
    }
}

/// Lets the other program copy in the background, instead of freezing until
/// everything has arrived.
impl IDataObjectAsyncCapability_Impl for VirtualFiles_Impl {
    fn SetAsyncMode(&self, _: BOOL) -> Result<()> {
        Ok(())
    }

    fn GetAsyncMode(&self) -> Result<BOOL> {
        Ok(true.into())
    }

    fn StartOperation(&self, _: Ref<IBindCtx>) -> Result<()> {
        self.busy.store(true, Ordering::Relaxed);
        Ok(())
    }

    fn InOperation(&self) -> Result<BOOL> {
        Ok(self.busy.load(Ordering::Relaxed).into())
    }

    fn EndOperation(&self, _: HRESULT, _: Ref<IBindCtx>, _: u32) -> Result<()> {
        self.busy.store(false, Ordering::Relaxed);
        Ok(())
    }
}

/// Copies bytes to memory that the caller will own.
fn memory(bytes: &[u8]) -> Result<STGMEDIUM> {
    // SAFETY: the block is as long as `bytes`, and it is written only while
    // locked. If it cannot be locked it is freed, as nobody else knows it.
    let block = unsafe {
        let block = GlobalAlloc(GMEM_MOVEABLE, bytes.len())?;
        let target = GlobalLock(block).cast::<u8>();
        if target.is_null() {
            let error = windows::core::Error::from_thread();
            let _ = GlobalFree(Some(block));
            return Err(error);
        }
        ptr::copy_nonoverlapping(bytes.as_ptr(), target, bytes.len());
        let _ = GlobalUnlock(block);
        block
    };
    Ok(STGMEDIUM {
        tymed: TYMED_HGLOBAL.0.cast_unsigned(),
        u: STGMEDIUM_0 { hGlobal: block },
        pUnkForRelease: ManuallyDrop::new(None),
    })
}

/// Builds a `FILEGROUPDESCRIPTORW`: a count, followed by the descriptors.
fn descriptors(items: &[Item]) -> Result<Vec<u8>> {
    let count = u32::try_from(items.len()).map_err(|_| E_FAIL)?;
    let mut bytes = Vec::with_capacity(4 + items.len() * size_of::<FILEDESCRIPTORW>());
    bytes.extend(count.to_ne_bytes());
    for item in items {
        let descriptor = describe(item)?;
        // SAFETY: the structure is packed plain data, so all its bytes have a
        // value, and the slice does not outlive it.
        bytes.extend_from_slice(unsafe {
            std::slice::from_raw_parts(
                (&raw const descriptor).cast::<u8>(),
                size_of::<FILEDESCRIPTORW>(),
            )
        });
    }
    Ok(bytes)
}

fn describe(item: &Item) -> Result<FILEDESCRIPTORW> {
    let mut descriptor = FILEDESCRIPTORW {
        dwFlags: (FD_ATTRIBUTES.0 | FD_PROGRESSUI.0 | FD_UNICODE.0).cast_unsigned(),
        cFileName: wide_name(&item.path)?,
        ..FILEDESCRIPTORW::default()
    };
    match item.kind {
        Kind::Directory => descriptor.dwFileAttributes = FILE_ATTRIBUTE_DIRECTORY.0,
        Kind::File { size, modified } => {
            descriptor.dwFileAttributes = FILE_ATTRIBUTE_NORMAL.0;
            descriptor.dwFlags |= FD_FILESIZE.0.cast_unsigned();
            (descriptor.nFileSizeHigh, descriptor.nFileSizeLow) = halves(size);
            if let Some(time) = modified.and_then(file_time) {
                descriptor.dwFlags |= FD_WRITESTIME.0.cast_unsigned();
                descriptor.ftLastWriteTime = time;
            }
        }
    }
    Ok(descriptor)
}

/// The path as the shell wants it: in a fixed array that ends in zero.
fn wide_name(path: &Path) -> Result<[u16; 260]> {
    let mut name = [0; 260];
    let wide: Vec<u16> = path.as_os_str().encode_wide().collect();
    if wide.len() >= name.len() {
        return Err(ERROR_FILENAME_EXCED_RANGE.into());
    }
    name[..wide.len()].copy_from_slice(&wide);
    Ok(name)
}

#[expect(clippy::cast_possible_truncation, reason = "each half has 32 bits")]
fn halves(value: u64) -> (u32, u32) {
    ((value >> 32) as u32, value as u32)
}

fn file_time(time: SystemTime) -> Option<FILETIME> {
    let age = time.duration_since(UNIX_EPOCH).ok()?;
    let ticks = age
        .as_secs()
        .checked_add(EPOCH_DIFFERENCE_SECS)?
        .checked_mul(TICKS_PER_SEC)?;
    let (high, low) = halves(ticks);
    Some(FILETIME {
        dwLowDateTime: low,
        dwHighDateTime: high,
    })
}

/// Read-only access to the contents of a file.
#[implement(IStream, Agile = false)]
struct ContentsStream {
    contents: Mutex<Box<dyn Contents>>,
    size: u64,
}

/// Reads until the buffer is full or the file ends.
fn fill(contents: &mut dyn Contents, buffer: &mut [u8]) -> io::Result<usize> {
    let mut filled = 0;
    while filled < buffer.len() {
        match contents.read(&mut buffer[filled..]) {
            Ok(0) => break,
            Ok(count) => filled += count,
            Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
            Err(error) => return Err(error),
        }
    }
    Ok(filled)
}

impl ISequentialStream_Impl for ContentsStream_Impl {
    fn Read(&self, target: *mut core::ffi::c_void, length: u32, read: *mut u32) -> HRESULT {
        if target.is_null() {
            return E_POINTER;
        }
        // SAFETY: the caller guarantees `length` bytes that can be written. They
        // are given a value before being seen as a slice.
        let buffer = unsafe {
            ptr::write_bytes(target.cast::<u8>(), 0, length as usize);
            std::slice::from_raw_parts_mut(target.cast::<u8>(), length as usize)
        };
        let mut contents = self.contents.lock().unwrap_or_else(PoisonError::into_inner);
        let (count, result) = match fill(&mut **contents, buffer) {
            Ok(count) if count < buffer.len() => (count, S_FALSE),
            Ok(count) => (count, S_OK),
            Err(error) => (0, windows::core::Error::from(error).code()),
        };
        // SAFETY: the caller passes a valid pointer or null.
        if let Some(read) = unsafe { read.as_mut() } {
            *read = u32::try_from(count).unwrap_or(length);
        }
        result
    }

    fn Write(&self, _: *const core::ffi::c_void, _: u32, _: *mut u32) -> HRESULT {
        STG_E_ACCESSDENIED
    }
}

impl IStream_Impl for ContentsStream_Impl {
    fn Seek(&self, distance: i64, origin: STREAM_SEEK, position: *mut u64) -> Result<()> {
        let target = match origin {
            // The distance from the start is unsigned, in spite of its type.
            STREAM_SEEK_SET => SeekFrom::Start(distance.cast_unsigned()),
            STREAM_SEEK_CUR => SeekFrom::Current(distance),
            STREAM_SEEK_END => SeekFrom::End(distance),
            _ => return Err(STG_E_INVALIDFUNCTION.into()),
        };
        let mut contents = self.contents.lock().unwrap_or_else(PoisonError::into_inner);
        let reached = contents.seek(target)?;
        // SAFETY: the caller passes a valid pointer or null.
        if let Some(position) = unsafe { position.as_mut() } {
            *position = reached;
        }
        Ok(())
    }

    fn SetSize(&self, _: u64) -> Result<()> {
        Err(STG_E_ACCESSDENIED.into())
    }

    fn CopyTo(&self, _: Ref<IStream>, _: u64, _: *mut u64, _: *mut u64) -> Result<()> {
        Err(E_NOTIMPL.into())
    }

    fn Commit(&self, _: &STGC) -> Result<()> {
        Ok(())
    }

    fn Revert(&self) -> Result<()> {
        Err(E_NOTIMPL.into())
    }

    fn LockRegion(&self, _: u64, _: u64, _: &LOCKTYPE) -> Result<()> {
        Err(STG_E_INVALIDFUNCTION.into())
    }

    fn UnlockRegion(&self, _: u64, _: u64, _: u32) -> Result<()> {
        Err(STG_E_INVALIDFUNCTION.into())
    }

    fn Stat(&self, status: *mut STATSTG, _: &STATFLAG) -> Result<()> {
        // SAFETY: the caller passes a valid pointer or null.
        let status = unsafe { status.as_mut() }.ok_or(E_POINTER)?;
        *status = STATSTG {
            r#type: STGTY_STREAM.0.cast_unsigned(),
            cbSize: self.size,
            ..STATSTG::default()
        };
        Ok(())
    }

    fn Clone(&self) -> Result<IStream> {
        Err(E_NOTIMPL.into())
    }
}

#[cfg(test)]
mod tests {
    #![expect(clippy::unwrap_used)]
    use std::io::Cursor;

    use windows::Win32::System::{Com::CoIncrementMTAUsage, Memory::GlobalSize};

    use super::*;

    const TEXT: &[u8] = b"hello from far away";

    struct Fixed;

    impl Source for Fixed {
        fn items(&self) -> io::Result<Vec<Item>> {
            Ok(vec![
                Item {
                    path: "folder".into(),
                    kind: Kind::Directory,
                },
                Item {
                    path: r"folder\ñandú.txt".into(),
                    kind: Kind::File {
                        size: TEXT.len() as u64,
                        modified: Some(UNIX_EPOCH),
                    },
                },
            ])
        }

        fn open(&self, _: usize) -> io::Result<Box<dyn Contents>> {
            Ok(Box::new(Cursor::new(TEXT)))
        }
    }

    fn object() -> IDataObject {
        // SAFETY: it has no preconditions.
        unsafe { CoIncrementMTAUsage() }.unwrap();
        VirtualFiles::new(Arc::new(Fixed)).into()
    }

    #[test]
    fn descriptors_should_have_the_layout_the_shell_expects() {
        let bytes = descriptors(&Fixed.items().unwrap()).unwrap();
        assert_eq!((bytes.len(), bytes[0]), (4 + 2 * 592, 2));
    }

    #[test]
    fn long_paths_should_be_rejected() {
        assert!(wide_name(Path::new(&"a".repeat(260))).is_err());
    }

    #[test]
    fn unix_epoch_should_convert_to_the_documented_value() {
        let time = file_time(UNIX_EPOCH).unwrap();
        let ticks = u64::from(time.dwHighDateTime) << 32 | u64::from(time.dwLowDateTime);
        assert_eq!(ticks, 116_444_736_000_000_000);
    }

    #[test]
    fn descriptor_list_should_be_offered_as_memory() {
        let wanted = format(Formats::get().descriptor, TYMED_HGLOBAL);
        // SAFETY: `wanted` outlives the call and the medium holds memory.
        let size = unsafe { GlobalSize(object().GetData(&raw const wanted).unwrap().u.hGlobal) };
        assert!(size >= 4 + 2 * 592);
    }

    #[test]
    fn contents_should_be_readable_in_parts() {
        let mut wanted = format(Formats::get().contents, TYMED_ISTREAM);
        wanted.lindex = 1;
        let mut buffer = [0_u8; 64];
        let mut read = 0;
        // SAFETY: every pointer is valid for the length given.
        unsafe {
            let medium = object().GetData(&raw const wanted).unwrap();
            let stream = (*medium.u.pstm).clone().unwrap();
            stream.Seek(6, STREAM_SEEK_SET, None).unwrap();
            let result = stream.Read(buffer.as_mut_ptr().cast(), 64, Some(&raw mut read));
            assert_eq!(result, S_FALSE);
        }
        assert_eq!(&buffer[..read as usize], &TEXT[6..]);
    }

    #[test]
    fn directories_should_have_no_contents() {
        let mut wanted = format(Formats::get().contents, TYMED_ISTREAM);
        wanted.lindex = 0;
        // SAFETY: `wanted` outlives the call.
        assert!(unsafe { object().GetData(&raw const wanted) }.is_err());
    }
}
