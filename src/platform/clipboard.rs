//! Sensitive clipboard IO is deliberately separate from NSH's ordinary clipboard command.
use safay_app::{Zeroizing, session::Error};
use std::time::Duration;

#[cfg(target_os = "macos")]
pub fn copy(
    text: Zeroizing<String>,
    ttl: Duration,
    controller: std::sync::Arc<safay_app::controller::Controller>,
    epoch: u64,
) -> Result<(), Error> {
    use nsh_platform_macos::{
        objc2_app_kit::{NSPasteboard, NSPasteboardTypeString},
        objc2_foundation::{NSArray, NSData, NSString},
    };
    let (tx, rx) = std::sync::mpsc::sync_channel(1);
    dispatch2::DispatchQueue::main().exec_async(move || {
        let result = controller.at_epoch(epoch, || {
            let board = NSPasteboard::generalPasteboard();
            let concealed = NSString::from_str("org.nspasteboard.ConcealedType");
            let transient = NSString::from_str("org.nspasteboard.TransientType");
            let string_type = unsafe { NSPasteboardTypeString };
            board.clearContents();
            // No owner callback; AppKit copies the immutable type list and payloads.
            unsafe {
                board.declareTypes_owner(&NSArray::from_slice(&[string_type, &concealed, &transient]), None);
            }
            let ok = board.setData_forType(Some(&NSData::new()), &concealed)
                && board.setData_forType(Some(&NSData::new()), &transient)
                && board.setString_forType(&NSString::from_str(text.as_str()), string_type);
            if !ok {
                board.clearContents();
                return Err(Error::Storage);
            }
            let count = board.changeCount();
            let when = dispatch2::DispatchTime::try_from(ttl).map_err(|_| {
                board.clearContents();
                Error::Storage
            })?;
            dispatch2::DispatchQueue::main()
                .after(when, move || {
                    let board = NSPasteboard::generalPasteboard();
                    if board.changeCount() == count {
                        board.clearContents();
                    }
                })
                .map_err(|_| {
                    board.clearContents();
                    Error::Storage
                })?;
            Ok(())
        });
        let _ = tx.send(result);
    });
    rx.recv().map_err(|_| Error::Storage)?
}

#[cfg(target_os = "windows")]
pub fn copy(
    text: Zeroizing<String>,
    ttl: Duration,
    controller: std::sync::Arc<safay_app::controller::Controller>,
    epoch: u64,
) -> Result<(), Error> {
    use windows_sys::Win32::{
        Foundation::GlobalFree,
        System::{DataExchange::*, Memory::*, Ole::CF_UNICODETEXT, Threading::GetCurrentProcessId},
        UI::WindowsAndMessaging::*,
    };
    // Win32 owns each successful HGLOBAL; failed transfers are freed here.
    unsafe fn put(format: u32, bytes: &[u8]) -> bool {
        unsafe {
            let memory = GlobalAlloc(GMEM_MOVEABLE, bytes.len());
            if memory.is_null() {
                return false;
            }
            let destination = GlobalLock(memory);
            if destination.is_null() {
                GlobalFree(memory);
                return false;
            }
            std::ptr::copy_nonoverlapping(bytes.as_ptr(), destination.cast::<u8>(), bytes.len());
            GlobalUnlock(memory);
            if SetClipboardData(format, memory).is_null() {
                GlobalFree(memory);
                false
            } else {
                true
            }
        }
    }
    let mut count = 0;
    controller.at_epoch(epoch, || unsafe {
        let window = GetForegroundWindow();
        let mut process = 0;
        GetWindowThreadProcessId(window, &mut process);
        if window.is_null() || process != GetCurrentProcessId() || OpenClipboard(window) == 0 {
            return Err(Error::Storage);
        }
        let result = (|| {
            if EmptyClipboard() == 0 {
                return Err(Error::Storage);
            }
            for name in ["CanIncludeInClipboardHistory", "CanUploadToCloudClipboard"] {
                let name: Vec<u16> = name.encode_utf16().chain(Some(0)).collect();
                let format = RegisterClipboardFormatW(name.as_ptr());
                if format == 0 || !put(format, &0u32.to_ne_bytes()) {
                    EmptyClipboard();
                    return Err(Error::Storage);
                }
            }
            let units: Zeroizing<Vec<u16>> = Zeroizing::new(text.encode_utf16().chain(Some(0)).collect());
            let bytes = std::slice::from_raw_parts(units.as_ptr().cast::<u8>(), units.len() * 2);
            if !put(u32::from(CF_UNICODETEXT), bytes) {
                EmptyClipboard();
                return Err(Error::Storage);
            }
            Ok(())
        })();
        CloseClipboard();
        // Read after `CloseClipboard`: Windows synthesizes compatible text formats (CF_TEXT, CF_OEMTEXT, CF_LOCALE)
        // on close, which advances the clipboard sequence number.
        if result.is_ok() {
            count = GetClipboardSequenceNumber();
        }
        result
    })?;
    windows_expiry(count, ttl);
    Ok(())
}

#[cfg(target_os = "linux")]
pub fn copy(
    text: Zeroizing<String>,
    ttl: Duration,
    controller: std::sync::Arc<safay_app::controller::Controller>,
    epoch: u64,
) -> Result<(), Error> {
    use nsh_platform_linux::gtk4::{gdk, glib, prelude::*};
    let (tx, rx) = std::sync::mpsc::sync_channel(1);
    glib::MainContext::default().invoke(move || {
        let result = controller.at_epoch(epoch, || {
            let display = gdk::Display::default().ok_or(Error::Storage)?;
            let clipboard = display.clipboard();
            let content = gdk::ContentProvider::for_value(&text.as_str().to_value());
            let hint = gdk::ContentProvider::for_bytes("x-kde-passwordManagerHint", &glib::Bytes::from_static(b"secret"));
            let owner = gdk::ContentProvider::new_union(&[content, hint]);
            clipboard.set_content(Some(&owner)).map_err(|_| Error::Storage)?;
            glib::timeout_add_local_once(ttl, move || {
                if clipboard.content().as_ref() == Some(&owner) {
                    let _ = clipboard.set_content(None::<&gdk::ContentProvider>);
                }
            });
            Ok(())
        });
        let _ = tx.send(result);
    });
    rx.recv().map_err(|_| Error::Storage)?
}

// Android: marked sensitive, so the system's preview and keyboards do not show the code, and taken off the clipboard
// again when it expires (`platform::android`).
#[cfg(target_os = "android")]
pub fn copy(
    text: Zeroizing<String>,
    ttl: Duration,
    controller: std::sync::Arc<safay_app::controller::Controller>,
    epoch: u64,
) -> Result<(), Error> {
    controller.at_epoch(epoch, || if super::android::copy_sensitive(&text, ttl) { Ok(()) } else { Err(Error::Storage) })
}
/// Nothing is left to do on the interface's thread.
#[cfg(target_os = "android")]
pub fn flush() {}

// iOS: the pasteboard, which only the main thread reaches. The vault's thread leaves the code here and the interface
// puts it on the pasteboard as it shows the copy ([`flush`]): for this device only, expiring after the setting's time.
#[cfg(target_os = "ios")]
static PENDING: std::sync::Mutex<Option<(Zeroizing<String>, Duration)>> = std::sync::Mutex::new(None);
#[cfg(target_os = "ios")]
pub fn copy(
    text: Zeroizing<String>,
    ttl: Duration,
    controller: std::sync::Arc<safay_app::controller::Controller>,
    epoch: u64,
) -> Result<(), Error> {
    controller.at_epoch(epoch, || {
        *PENDING.lock().map_err(|_| Error::Storage)? = Some((text, ttl));
        Ok(())
    })
}
/// Puts the code a copy left on the pasteboard. Call it on the interface's thread.
#[cfg(target_os = "ios")]
pub fn flush() {
    if let Some((text, ttl)) = PENDING.lock().ok().and_then(|mut pending| pending.take()) {
        let copied = std::sync::Arc::new(std::sync::Mutex::new(Some(text)));
        dispatch2::DispatchQueue::main().exec_async(move || {
            if let Some(text) = copied.lock().ok().and_then(|mut t| t.take()) {
                super::ios::copy_sensitive(&text, ttl);
            }
        });
    }
}

// "QR Code from Clipboard": the image on the clipboard as encoded bytes (PNG, or BMP on Windows) for
// `files::decode_clipboard_qr`. `None` when the clipboard holds no image. Call it off the interface's thread.

/// macOS: anything `NSImage` reads from the pasteboard (a screenshot, a copied image, an image file copied in Finder).
#[cfg(target_os = "macos")]
pub fn image() -> Option<Vec<u8>> {
    use nsh_platform_macos::{
        objc2::AllocAnyThread,
        objc2_app_kit::{NSBitmapImageFileType, NSBitmapImageRep, NSImage, NSPasteboard},
        objc2_foundation::NSDictionary,
    };
    let board = NSPasteboard::generalPasteboard();
    let image = NSImage::initWithPasteboard(NSImage::alloc(), &board)?;
    let tiff = image.TIFFRepresentation()?;
    let rep = NSBitmapImageRep::imageRepWithData(&tiff)?;
    let png = unsafe { rep.representationUsingType_properties(NSBitmapImageFileType::PNG, &NSDictionary::new()) }?;
    Some(png.to_vec())
}

/// Windows: the "PNG" format browsers and the Snipping Tool add, else the bitmap every image copy has, as a BMP file.
#[cfg(target_os = "windows")]
pub fn image() -> Option<Vec<u8>> {
    use windows_sys::Win32::System::{DataExchange::*, Memory::*, Ole::CF_DIB};
    unsafe fn read(format: u32) -> Option<Vec<u8>> {
        unsafe {
            if format == 0 || IsClipboardFormatAvailable(format) == 0 {
                return None;
            }
            let memory = GetClipboardData(format);
            if memory.is_null() {
                return None;
            }
            let data = GlobalLock(memory);
            if data.is_null() {
                return None;
            }
            let bytes = std::slice::from_raw_parts(data.cast::<u8>(), GlobalSize(memory)).to_vec();
            GlobalUnlock(memory);
            Some(bytes)
        }
    }
    unsafe {
        if OpenClipboard(std::ptr::null_mut()) == 0 {
            return None;
        }
        let name: Vec<u16> = "PNG".encode_utf16().chain(Some(0)).collect();
        let png = read(RegisterClipboardFormatW(name.as_ptr()));
        let found = png.or_else(|| read(u32::from(CF_DIB)).and_then(|dib| bmp_file(&dib)));
        CloseClipboard();
        found
    }
}
/// A CF_DIB (a BITMAPINFOHEADER, its color masks or table, the pixels) with the file header a .bmp starts with.
#[cfg(any(target_os = "windows", test))]
fn bmp_file(dib: &[u8]) -> Option<Vec<u8>> {
    let u32_at = |i: usize| dib.get(i..i + 4).map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]));
    let header = u32_at(0)?;
    let bits = u16::from_le_bytes([*dib.get(14)?, *dib.get(15)?]);
    let compression = u32_at(16)?;
    let colors = match u32_at(32)? {
        0 if bits <= 8 => 1 << bits,
        n => n,
    };
    // BI_BITFIELDS after a plain 40-byte header: three color masks follow it.
    let masks = if compression == 3 && header == 40 { 12 } else { 0 };
    let offset = 14u32.checked_add(header)?.checked_add(masks)?.checked_add(colors.checked_mul(4)?)?;
    let size = u32::try_from(dib.len()).ok()?.checked_add(14)?;
    let mut file = Vec::with_capacity(size as usize);
    file.extend_from_slice(b"BM");
    file.extend_from_slice(&size.to_le_bytes());
    file.extend_from_slice(&0u32.to_le_bytes());
    file.extend_from_slice(&offset.to_le_bytes());
    file.extend_from_slice(dib);
    Some(file)
}

/// Linux: the clipboard's texture through GTK, on its main loop, as PNG.
#[cfg(target_os = "linux")]
pub fn image() -> Option<Vec<u8>> {
    use nsh_platform_linux::gtk4::{gdk, glib, prelude::*};
    let (tx, rx) = std::sync::mpsc::sync_channel(1);
    glib::MainContext::default().invoke(move || {
        let Some(display) = gdk::Display::default() else {
            let _ = tx.send(None);
            return;
        };
        let clipboard = display.clipboard();
        glib::MainContext::default().spawn_local(async move {
            let texture = clipboard.read_texture_future().await.ok().flatten();
            let _ = tx.send(texture.map(|t| t.save_to_png_bytes().to_vec()));
        });
    });
    rx.recv().ok().flatten()
}

pub struct NativeClipboard;
impl safay_app::clipboard::SecretClipboard for NativeClipboard {
    fn copy(
        &self,
        text: Zeroizing<String>,
        ttl: Duration,
        controller: std::sync::Arc<safay_app::controller::Controller>,
        epoch: u64,
    ) -> Result<(), Error> {
        copy(text, ttl, controller, epoch)
    }
}

#[cfg(target_os = "windows")]
fn windows_expiry(sequence: u32, ttl: Duration) {
    use windows_sys::Win32::System::DataExchange::*;
    static SENDER: std::sync::OnceLock<std::sync::mpsc::Sender<(u32, Duration)>> = std::sync::OnceLock::new();
    let sender = SENDER.get_or_init(|| {
        let (tx, rx) = std::sync::mpsc::channel::<(u32, Duration)>();
        std::thread::spawn(move || {
            let mut pending: Option<(u32, std::time::Instant)> = None;
            loop {
                let result = match pending {
                    Some((_, deadline)) => rx.recv_timeout(deadline.saturating_duration_since(std::time::Instant::now())),
                    None => rx.recv().map_err(|_| std::sync::mpsc::RecvTimeoutError::Disconnected),
                };
                match result {
                    Ok((count, duration)) => {
                        let now = std::time::Instant::now();
                        pending = Some((count, now.checked_add(duration).unwrap_or(now)));
                    }
                    Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {
                        if let Some((count, _)) = pending.take() {
                            unsafe {
                                for _ in 0..5 {
                                    if GetClipboardSequenceNumber() != count {
                                        break;
                                    }
                                    if OpenClipboard(std::ptr::null_mut()) != 0 {
                                        if GetClipboardSequenceNumber() == count {
                                            EmptyClipboard();
                                        }
                                        CloseClipboard();
                                        break;
                                    }
                                    std::thread::sleep(Duration::from_millis(10));
                                }
                            }
                        }
                    }
                    Err(_) => break,
                }
            }
        });
        tx
    });
    let _ = sender.send((sequence, ttl));
}

#[cfg(all(test, target_os = "windows"))]
mod tests {
    use super::*;
    use windows_sys::Win32::System::{DataExchange::*, Memory::*, Ole::CF_UNICODETEXT};

    /// Verifies Windows secret-clipboard markers (`CanIncludeInClipboardHistory = 0`,
    /// `CanUploadToCloudClipboard = 0`), TTL expiry clearing, and non-clobbering when another write
    /// supersedes ours. Not run by default as it uses the real system clipboard:
    /// `cargo test -- --ignored secret_clipboard_marks_and_expires_on_windows`.
    #[test]
    #[ignore = "uses the system clipboard"]
    fn secret_clipboard_marks_and_expires_on_windows() {
        unsafe fn read_u32_format(name: &str) -> Option<u32> {
            let wide: Vec<u16> = name.encode_utf16().chain(Some(0)).collect();
            let format = unsafe { RegisterClipboardFormatW(wide.as_ptr()) };
            if format == 0 || unsafe { IsClipboardFormatAvailable(format) } == 0 {
                return None;
            }
            let handle = unsafe { GetClipboardData(format) };
            if handle.is_null() {
                return None;
            }
            let ptr = unsafe { GlobalLock(handle) } as *const u8;
            if ptr.is_null() {
                return None;
            }
            let mut bytes = [0u8; 4];
            unsafe {
                std::ptr::copy_nonoverlapping(ptr, bytes.as_mut_ptr(), 4);
                GlobalUnlock(handle);
            }
            Some(u32::from_ne_bytes(bytes))
        }
        unsafe fn put(format: u32, bytes: &[u8]) {
            unsafe {
                let mem = GlobalAlloc(GMEM_MOVEABLE, bytes.len());
                assert!(!mem.is_null());
                let dst = GlobalLock(mem);
                assert!(!dst.is_null());
                std::ptr::copy_nonoverlapping(bytes.as_ptr(), dst.cast::<u8>(), bytes.len());
                GlobalUnlock(mem);
                assert!(!SetClipboardData(format, mem).is_null());
            }
        }
        unsafe {
            assert_ne!(OpenClipboard(std::ptr::null_mut()), 0, "OpenClipboard must succeed");
            assert_ne!(EmptyClipboard(), 0);
            for name in ["CanIncludeInClipboardHistory", "CanUploadToCloudClipboard"] {
                let wide: Vec<u16> = name.encode_utf16().chain(Some(0)).collect();
                let format = RegisterClipboardFormatW(wide.as_ptr());
                assert_ne!(format, 0);
                put(format, &0u32.to_ne_bytes());
            }
            let units: Vec<u16> = "123456".encode_utf16().chain(Some(0)).collect();
            let bytes = std::slice::from_raw_parts(units.as_ptr().cast::<u8>(), units.len() * 2);
            put(u32::from(CF_UNICODETEXT), bytes);
            assert_eq!(read_u32_format("CanIncludeInClipboardHistory"), Some(0));
            assert_eq!(read_u32_format("CanUploadToCloudClipboard"), Some(0));
            assert_ne!(IsClipboardFormatAvailable(u32::from(CF_UNICODETEXT)), 0);
            CloseClipboard();
            let seq = GetClipboardSequenceNumber();

            // Schedule expiry and verify the clipboard is cleared automatically after TTL.
            windows_expiry(seq, Duration::from_millis(250));
            std::thread::sleep(Duration::from_millis(500));
            assert_eq!(IsClipboardFormatAvailable(u32::from(CF_UNICODETEXT)), 0, "clipboard must clear on TTL");

            // Schedule expiry again, then supersede with another copy before TTL: our expiry must not clear it.
            assert_ne!(OpenClipboard(std::ptr::null_mut()), 0);
            assert_ne!(EmptyClipboard(), 0);
            put(u32::from(CF_UNICODETEXT), bytes);
            CloseClipboard();
            let seq2 = GetClipboardSequenceNumber();
            windows_expiry(seq2, Duration::from_millis(250));

            assert_ne!(OpenClipboard(std::ptr::null_mut()), 0);
            assert_ne!(EmptyClipboard(), 0);
            let other: Vec<u16> = "keep-me".encode_utf16().chain(Some(0)).collect();
            let other_bytes = std::slice::from_raw_parts(other.as_ptr().cast::<u8>(), other.len() * 2);
            put(u32::from(CF_UNICODETEXT), other_bytes);
            CloseClipboard();

            std::thread::sleep(Duration::from_millis(450));
            assert_ne!(IsClipboardFormatAvailable(u32::from(CF_UNICODETEXT)), 0, "superseded clipboard must not be cleared");

            // Clean up synthetic test text.
            if OpenClipboard(std::ptr::null_mut()) != 0 {
                EmptyClipboard();
                CloseClipboard();
            }
        }
    }
}

#[cfg(test)]
mod bmp_tests {
    /// A CF_DIB is a .bmp without its 14-byte file header; putting it back must read the same pixels.
    #[test]
    fn a_dib_reads_back_as_the_same_bitmap() {
        let uri = "otpauth://totp/RFC:public?secret=GEZDGNBVGY3TQOJQGEZDGNBVGY3TQOJQ&issuer=RFC";
        let qr = qrcode::QrCode::new(uri.as_bytes()).unwrap().render::<image::Luma<u8>>().min_dimensions(200, 200).build();
        for picture in [image::DynamicImage::ImageLuma8(qr.clone()).to_rgb8().into(), image::DynamicImage::ImageLuma8(qr).to_rgba8().into()]
        {
            let picture: image::DynamicImage = picture;
            let mut file = std::io::Cursor::new(Vec::new());
            picture.write_to(&mut file, image::ImageFormat::Bmp).unwrap();
            let rebuilt = super::bmp_file(&file.get_ref()[14..]).unwrap();
            assert_eq!(rebuilt, *file.get_ref());
            assert_eq!(crate::platform::files::decode_clipboard_qr(&rebuilt).unwrap(), uri);
        }
        assert!(super::bmp_file(&[0; 8]).is_none());
    }
}
