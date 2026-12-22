//! Drag and drop through OLE.
//!
//! Files that are not on this computer are offered as a list of descriptors and
//! a stream for each file, the way archives and mail attachments are. The object
//! that offers them lives in the multithreaded apartment, so the other program
//! reads from threads of its own and no window ever waits for the network.

mod data;
pub(crate) mod programs;

use std::{
    io,
    os::windows::ffi::OsStrExt,
    path::{Path, PathBuf},
    sync::{
        Arc, OnceLock,
        atomic::{AtomicBool, Ordering},
    },
    thread,
};

use windows::{
    Win32::{
        Foundation::{
            DRAGDROP_S_CANCEL, DRAGDROP_S_DROP, DRAGDROP_S_USEDEFAULTCURSORS, HWND, POINT, S_OK,
        },
        System::{
            Com::{CoIncrementMTAUsage, IDataObject},
            Ole::{
                DROPEFFECT, DROPEFFECT_COPY, DROPEFFECT_NONE, DoDragDrop, IDropSource,
                IDropSource_Impl, OleInitialize, OleUninitialize,
            },
            SystemServices::{MK_LBUTTON, MODIFIERKEYS_FLAGS},
            Threading::{AttachThreadInput, GetCurrentThreadId},
        },
        UI::{
            Shell::{
                BHID_DataObject, Common::ITEMIDLIST, ILCreateFromPathW, ILFree,
                SHCreateShellItemArrayFromIDLists,
            },
            WindowsAndMessaging::{
                GA_ROOT, GetAncestor, GetCursorPos, GetForegroundWindow, GetWindowThreadProcessId,
                WindowFromPoint,
            },
        },
    },
    core::{AgileReference, BOOL, HRESULT, PCWSTR, implement},
};

use crate::{Outcome, Source, Window};

pub(crate) fn has_pointer(window: Window) -> bool {
    let mut point = POINT::default();
    // SAFETY: `point` is valid for writing, and stale handles are harmless.
    unsafe {
        GetCursorPos(&raw mut point).is_ok()
            && GetAncestor(WindowFromPoint(point), GA_ROOT) == handle(window)
    }
}

pub(crate) fn drag_files(window: Window, paths: Vec<PathBuf>) -> io::Result<Outcome> {
    on_drag_thread(window, move || local_object(&paths))
}

pub(crate) fn drag_source(window: Window, source: Arc<dyn Source>) -> io::Result<Outcome> {
    let object = in_multithreaded_apartment(move || {
        AgileReference::new(&IDataObject::from(data::VirtualFiles::new(source)))
    })?;
    on_drag_thread(window, move || object.resolve())
}

/// Runs the drag in a thread of its own, so that the window keeps working.
fn on_drag_thread(
    window: Window,
    object: impl FnOnce() -> windows::core::Result<IDataObject> + Send,
) -> io::Result<Outcome> {
    join(thread::scope(|scope| {
        scope.spawn(|| drag(window, object)).join()
    }))
}

fn in_multithreaded_apartment<T: Send>(
    work: impl FnOnce() -> windows::core::Result<T> + Send,
) -> io::Result<T> {
    /// Keeps the apartment alive for as long as the process: other programs may
    /// go on reading after the drag.
    static APARTMENT: OnceLock<Result<(), windows::core::Error>> = OnceLock::new();
    APARTMENT
        // SAFETY: it has no preconditions, and the apartment is never released.
        .get_or_init(|| unsafe { CoIncrementMTAUsage() }.map(|_| ()))
        .clone()?;
    // A thread that does not choose an apartment belongs to that one.
    join(thread::scope(|scope| scope.spawn(work).join()))
}

fn join<T>(result: thread::Result<windows::core::Result<T>>) -> io::Result<T> {
    match result {
        Ok(result) => result.map_err(io::Error::from),
        Err(_) => Err(io::Error::other("the shell stopped unexpectedly")),
    }
}

fn drag(
    window: Window,
    object: impl FnOnce() -> windows::core::Result<IDataObject>,
) -> windows::core::Result<Outcome> {
    let _ole = Ole::initialize()?;
    let _input = SharedInput::with(window);
    let object = object()?;
    let returned = Arc::new(AtomicBool::new(false));
    let source = IDropSource::from(DropSource {
        window,
        returned: Arc::clone(&returned),
    });
    let mut effect = DROPEFFECT_NONE;
    // SAFETY: OLE is initialized, and every argument outlives the call.
    let result = unsafe { DoDragDrop(&object, &source, DROPEFFECT_COPY, &raw mut effect) };
    result.ok()?;
    Ok(if returned.load(Ordering::Relaxed) {
        Outcome::Returned
    } else if result == DRAGDROP_S_DROP {
        Outcome::Dropped
    } else {
        Outcome::Cancelled
    })
}

struct Ole;

impl Ole {
    fn initialize() -> windows::core::Result<Self> {
        // SAFETY: it is balanced by the call in `drop`, in the same thread.
        unsafe { OleInitialize(None) }.map(|()| Self)
    }
}

impl Drop for Ole {
    fn drop(&mut self) {
        // SAFETY: `initialize` succeeded in this thread.
        unsafe { OleUninitialize() }
    }
}

/// Shares the state of the mouse with the thread of the window. The button was
/// pressed there, and a drag only goes on while its own thread sees it pressed.
struct SharedInput {
    this: u32,
    window: u32,
}

impl SharedInput {
    fn with(window: Window) -> Self {
        // SAFETY: a handle that is not valid makes these calls fail, no more.
        unsafe {
            let shared = Self {
                this: GetCurrentThreadId(),
                window: GetWindowThreadProcessId(handle(window), None),
            };
            // Without it the drag may end at once, which is harmless.
            let _ = AttachThreadInput(shared.this, shared.window, true);
            shared
        }
    }
}

impl Drop for SharedInput {
    fn drop(&mut self) {
        // SAFETY: as in `with`.
        unsafe {
            let _ = AttachThreadInput(self.this, self.window, false);
        }
    }
}

fn handle(window: Window) -> HWND {
    HWND(window.0 as *mut core::ffi::c_void)
}

/// Decides when the drag ends.
#[implement(IDropSource)]
struct DropSource {
    window: Window,
    returned: Arc<AtomicBool>,
}

impl DropSource {
    /// Whether the pointer is over the window it came from. While another window
    /// is active, such as after Alt+Tab, the user is on the way to that one.
    fn is_back(&self) -> bool {
        // SAFETY: it has no preconditions.
        let active = unsafe { GetForegroundWindow() };
        active == handle(self.window) && has_pointer(self.window)
    }
}

impl IDropSource_Impl for DropSource_Impl {
    fn QueryContinueDrag(&self, escape: BOOL, keys: MODIFIERKEYS_FLAGS) -> HRESULT {
        if escape.as_bool() {
            DRAGDROP_S_CANCEL
        } else if self.is_back() {
            self.returned.store(true, Ordering::Relaxed);
            DRAGDROP_S_CANCEL
        } else if keys.contains(MK_LBUTTON) {
            S_OK
        } else {
            DRAGDROP_S_DROP
        }
    }

    fn GiveFeedback(&self, _effect: DROPEFFECT) -> HRESULT {
        DRAGDROP_S_USEDEFAULTCURSORS
    }
}

/// A shell identifier that frees itself.
struct ItemId(*mut ITEMIDLIST);

impl ItemId {
    fn of(path: &Path) -> windows::core::Result<Self> {
        let wide: Vec<u16> = path.as_os_str().encode_wide().chain([0]).collect();
        // SAFETY: `wide` ends in zero and outlives the call.
        let id = unsafe { ILCreateFromPathW(PCWSTR(wide.as_ptr())) };
        if id.is_null() {
            return Err(windows::Win32::Foundation::ERROR_FILE_NOT_FOUND.into());
        }
        Ok(Self(id))
    }
}

impl Drop for ItemId {
    fn drop(&mut self) {
        // SAFETY: `self.0` came from the shell and is freed only here.
        unsafe { ILFree(Some(self.0)) }
    }
}

/// The same object the file explorer would offer for these files.
fn local_object(paths: &[PathBuf]) -> windows::core::Result<IDataObject> {
    let owners = paths
        .iter()
        .map(|path| ItemId::of(path))
        .collect::<windows::core::Result<Vec<_>>>()?;
    let ids: Vec<*const ITEMIDLIST> = owners.iter().map(|id| id.0.cast_const()).collect();
    // SAFETY: `owners` keeps the identifiers alive until the end of the function.
    unsafe { SHCreateShellItemArrayFromIDLists(&ids)?.BindToHandler(None, &BHID_DataObject) }
}

#[cfg(test)]
mod tests {
    #![expect(clippy::unwrap_used)]
    use std::{
        fs,
        io::Cursor,
        time::{Duration, Instant, UNIX_EPOCH},
    };

    use windows::Win32::{
        Foundation::POINTL,
        System::Ole::IDropTarget,
        UI::{
            Shell::{BHID_SFUIObject, IShellItem, SHCreateItemFromParsingName},
            WindowsAndMessaging::{
                DispatchMessageW, MSG, PM_REMOVE, PeekMessageW, TranslateMessage,
            },
        },
    };

    use super::*;
    use crate::{Contents, Item, Kind};

    const PATIENCE: Duration = Duration::from_secs(20);
    const SIZE: usize = 5_000_000;

    /// A folder with a file large enough to need many reads.
    struct Generated;

    fn contents() -> Vec<u8> {
        (0..=250).cycle().take(SIZE).collect()
    }

    impl Source for Generated {
        fn items(&self) -> io::Result<Vec<Item>> {
            Ok(vec![
                Item {
                    path: "site".into(),
                    kind: Kind::Directory,
                },
                Item {
                    path: r"site\página.bin".into(),
                    kind: Kind::File {
                        size: SIZE as u64,
                        modified: Some(UNIX_EPOCH + Duration::from_secs(1_700_000_000)),
                    },
                },
            ])
        }

        fn open(&self, _: usize) -> io::Result<Box<dyn Contents>> {
            Ok(Box::new(Cursor::new(contents())))
        }
    }

    /// Does what the file explorer does when something is dropped on a folder.
    fn drop_on(folder: &Path, object: &IDataObject) {
        let path: Vec<u16> = folder.as_os_str().encode_wide().chain([0]).collect();
        let point = POINTL::default();
        let mut effect = DROPEFFECT_COPY;
        // SAFETY: OLE is initialized by the caller and the arguments are alive.
        unsafe {
            let item: IShellItem =
                SHCreateItemFromParsingName(PCWSTR(path.as_ptr()), None).unwrap();
            let target: IDropTarget = item.BindToHandler(None, &BHID_SFUIObject).unwrap();
            target
                .DragEnter(object, MK_LBUTTON, point, &raw mut effect)
                .unwrap();
            target
                .Drop(object, MODIFIERKEYS_FLAGS(0), point, &raw mut effect)
                .unwrap();
        }
    }

    /// The shell needs the messages of the thread to go on.
    fn wait_until(done: impl Fn() -> bool) -> bool {
        let start = Instant::now();
        while start.elapsed() < PATIENCE {
            if done() {
                return true;
            }
            let mut message = MSG::default();
            // SAFETY: `message` is valid for writing.
            unsafe {
                while PeekMessageW(&raw mut message, None, 0, 0, PM_REMOVE).as_bool() {
                    let _ = TranslateMessage(&raw const message);
                    DispatchMessageW(&raw const message);
                }
            }
            thread::sleep(Duration::from_millis(10));
        }
        false
    }

    #[test]
    fn shell_should_copy_files_that_are_not_on_this_computer() {
        let folder = tempfile::tempdir().unwrap();
        let object = in_multithreaded_apartment(|| {
            AgileReference::new(&IDataObject::from(data::VirtualFiles::new(Arc::new(
                Generated,
            ))))
        })
        .unwrap();
        let _ole = Ole::initialize().unwrap();
        drop_on(folder.path(), &object.resolve().unwrap());

        let copy = folder.path().join("site").join("página.bin");
        assert!(wait_until(
            || fs::read(&copy).is_ok_and(|copied| copied == contents())
        ));
    }

    #[test]
    fn shell_should_copy_files_of_this_computer() {
        let folder = tempfile::tempdir().unwrap();
        let [from, to] = ["from", "to"].map(|name| folder.path().join(name));
        fs::create_dir(&from).unwrap();
        fs::create_dir(&to).unwrap();
        fs::write(from.join("notes.txt"), "hello").unwrap();

        let _ole = Ole::initialize().unwrap();
        drop_on(&to, &local_object(&[from.join("notes.txt")]).unwrap());

        let copy = to.join("notes.txt");
        assert!(wait_until(
            || fs::read(&copy).is_ok_and(|copied| copied == b"hello")
        ));
    }
}
