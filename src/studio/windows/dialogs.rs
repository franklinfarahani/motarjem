use crate::studio::{Status, Studio};
use gpui::*;
use raw_window_handle::{
    DisplayHandle, HandleError, HasDisplayHandle, HasWindowHandle, WindowHandle,
};

// rfd asks for both handles. GPUI 0.2.2 implements only the HWND on Windows.
pub(in crate::studio) struct Parent<'a>(pub &'a Window);

impl HasWindowHandle for Parent<'_> {
    fn window_handle(&self) -> Result<WindowHandle<'_>, HandleError> {
        HasWindowHandle::window_handle(self.0)
    }
}

impl HasDisplayHandle for Parent<'_> {
    fn display_handle(&self) -> Result<DisplayHandle<'_>, HandleError> {
        Ok(DisplayHandle::windows())
    }
}

// A blocking Windows dialog runs a nested message loop. Calling one inside
// cx.listener can re-enter GPUI while it still holds the mutable App borrow.
// Give each dialog its own thread and return only its result to the UI.
impl Studio {
    pub(in crate::studio) fn dialog<R: Send + 'static>(
        &mut self,
        cx: &mut Context<Self>,
        show: impl FnOnce() -> R + Send + 'static,
        finish: impl FnOnce(&mut Self, R, &mut Context<Self>) + 'static,
    ) {
        if self.busy {
            return;
        }
        self.stop();
        let (tx, rx) = async_channel::bounded(1);
        let thread = std::thread::Builder::new()
            .name("motarjem-dialog".into())
            .spawn(move || {
                let _ = tx.send_blocking(show());
            });
        if let Err(e) = thread {
            self.fail(
                e.into(),
                Status(
                    "Couldn’t open the dialog. Try again.",
                    "پنجره باز نشد. دوباره تلاش کنید.",
                ),
            );
            cx.notify();
            return;
        }
        self.busy = true;
        cx.notify();
        cx.spawn(async move |this, cx| {
            let result = rx.recv().await;
            this.update(cx, |s, cx| {
                s.busy = false;
                match result {
                    Ok(value) => finish(s, value, cx),
                    Err(e) => s.fail(
                        e.into(),
                        Status(
                            "The dialog closed unexpectedly. Try again.",
                            "پنجره ناگهان بسته شد. دوباره تلاش کنید.",
                        ),
                    ),
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    pub(in crate::studio) fn confirm(
        &mut self,
        message: impl Into<String>,
        action: &'static str,
        cx: &mut Context<Self>,
        accept: impl FnOnce(&mut Self, &mut Context<Self>) + 'static,
    ) {
        if self.busy {
            return;
        }
        self.stop();
        self.busy = true;
        cx.notify();
        let window = self.window;
        let message = message.into();
        let cancel = self.tr("Cancel", "لغو");
        // A download can finish outside a window event. Prompt on the owning window.
        cx.spawn(async move |this, cx| {
            let answer = window.update(cx, |_, window, cx| {
                window.prompt(
                    PromptLevel::Warning,
                    &message,
                    None,
                    &[PromptButton::cancel(cancel), PromptButton::new(action)],
                    cx,
                )
            });
            let confirmed = match answer {
                Ok(answer) => answer.await == Ok(1),
                Err(_) => false,
            };
            let _ = this.update(cx, |s, cx| {
                s.busy = false;
                if confirmed {
                    accept(s, cx);
                }
                cx.notify();
            });
        })
        .detach();
    }
}

// Only inspect windows belonging to the current integration test thread.
#[cfg(test)]
pub(in crate::studio) mod picker_test {
    use std::sync::atomic::{AtomicBool, Ordering};
    use windows_sys::Win32::{
        Foundation::HWND, System::Threading::GetCurrentThreadId, UI::WindowsAndMessaging::*,
    };

    pub static CANCELLED: AtomicBool = AtomicBool::new(false);

    pub static SAMPLE: std::sync::OnceLock<std::path::PathBuf> = std::sync::OnceLock::new();

    pub fn cancel_close(window: &gpui::Window) {
        use raw_window_handle::{HasWindowHandle, RawWindowHandle};
        let RawWindowHandle::Win32(handle) =
            HasWindowHandle::window_handle(window).unwrap().as_raw()
        else {
            unreachable!()
        };
        respond_to_dialog();
        unsafe {
            assert_ne!(PostMessageW(handle.hwnd.get() as HWND, WM_CLOSE, 0, 0), 0);
        }
    }

    fn respond_to_dialog() {
        unsafe extern "system" fn respond(hwnd: HWND, timer: isize) -> i32 {
            let mut name = [0; 32];
            unsafe {
                let action = if SAMPLE.get().is_some() {
                    IDOK
                } else {
                    IDCANCEL
                };
                let n = GetClassNameW(hwnd, name.as_mut_ptr(), name.len() as i32);
                if String::from_utf16_lossy(&name[..n as usize]) == "#32770"
                    && IsWindowVisible(hwnd) != 0
                    && PostMessageW(hwnd, WM_COMMAND, action as usize, 0) != 0
                {
                    KillTimer(std::ptr::null_mut(), timer as usize);
                    CANCELLED.store(action == IDCANCEL, Ordering::SeqCst);
                    return 0;
                }
            }
            1
        }
        unsafe extern "system" fn tick(_: HWND, _: u32, id: usize, _: u32) {
            unsafe {
                EnumThreadWindows(GetCurrentThreadId(), Some(respond), id as isize);
            }
        }
        unsafe {
            SetTimer(std::ptr::null_mut(), 0, 350, Some(tick));
        }
    }

    pub fn prepare(picker: rfd::FileDialog) -> rfd::FileDialog {
        respond_to_dialog();
        if let Some(file) = SAMPLE.get() {
            picker
                .set_directory(file.parent().unwrap())
                .set_file_name(file.file_name().unwrap().to_string_lossy())
        } else {
            picker
        }
    }
}
