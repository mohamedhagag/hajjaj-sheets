//! Files opened from the macOS Finder. They arrive as an Apple event, not on the command line.

use std::path::PathBuf;
use std::sync::{Mutex, OnceLock};

use eframe::egui::Context;
use objc2::rc::Retained;
use objc2::runtime::NSObject;
use objc2::{AnyThread, define_class, msg_send, sel};
use objc2_foundation::{
    NSAppleEventDescriptor, NSAppleEventManager, NSNotification, NSNotificationCenter, NSString, NSUserDefaults,
};

static FILES: Mutex<Vec<PathBuf>> = Mutex::new(vec![]);
static WAKE: OnceLock<Context> = OnceLock::new();

const fn code(s: &[u8; 4]) -> u32 {
    u32::from_be_bytes(*s)
}

define_class!(
    #[unsafe(super(NSObject))]
    #[name = "HajjajFinder"]
    struct Finder;

    impl Finder {
        #[unsafe(method(launching:))]
        fn launching(&self, _: &NSNotification) {
            unsafe {
                NSAppleEventManager::sharedAppleEventManager()
                    .setEventHandler_andSelector_forEventClass_andEventID(self, sel!(open:reply:), code(b"aevt"), code(b"odoc"));
            }
        }

        #[unsafe(method(open:reply:))]
        fn open(&self, event: &NSAppleEventDescriptor, _: &NSAppleEventDescriptor) {
            let Some(list) = event.paramDescriptorForKeyword(code(b"----")) else { return };
            // A lone file may come without a list around it.
            let n = list.numberOfItems();
            let items = if n == 0 { vec![list] } else { (1..=n).filter_map(|i| list.descriptorAtIndex(i)).collect() };
            for d in items {
                let url = d.coerceToDescriptorType(code(b"furl")).and_then(|d| d.fileURLValue());
                if let Some(p) = url.and_then(|u| u.path()) {
                    FILES.lock().unwrap().push(p.to_string().into());
                }
            }
            if let Some(c) = WAKE.get() {
                c.request_repaint();
            }
        }
    }
);

/// Call before the event loop starts, or the file the app was launched for is missed.
pub fn listen() {
    // We read the command line ourselves.
    let (no, key) = (NSString::from_str("NO"), NSString::from_str("NSTreatUnknownArgumentsAsOpen"));
    unsafe { NSUserDefaults::standardUserDefaults().setObject_forKey(Some(&no), &key) };
    let f: Retained<Finder> = unsafe { msg_send![Finder::alloc(), init] };
    let name = NSString::from_str("NSApplicationWillFinishLaunchingNotification");
    unsafe {
        NSNotificationCenter::defaultCenter().addObserver_selector_name_object(&f, sel!(launching:), Some(&name), None);
    }
    std::mem::forget(f); // needed for as long as the app runs
}

pub fn take(ctx: &Context) -> Vec<PathBuf> {
    WAKE.get_or_init(|| ctx.clone());
    std::mem::take(&mut *FILES.lock().unwrap())
}
