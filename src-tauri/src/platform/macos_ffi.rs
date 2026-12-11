//! Low-level macOS framework FFI bindings (CoreFoundation, ApplicationServices/AX,
//! CoreGraphics, and Objective-C runtime / AppKit) with RAII ownership guards.
//!
//! Strictly uses macOS system frameworks directly via `#[link]` so zero extra
//! Cargo dependencies are required.

#![allow(non_upper_case_globals, dead_code)]

use std::ffi::{c_char, c_void, CStr, CString};
use std::ptr;

// ============================================================================
// CoreFoundation
// ============================================================================

pub type CFTypeRef = *const c_void;
pub type CFAllocatorRef = *const c_void;
pub type CFStringRef = *const c_void;
pub type CFDictionaryRef = *const c_void;
pub type CFBooleanRef = *const c_void;
pub type CFRunLoopRef = *mut c_void;
pub type CFRunLoopSourceRef = *mut c_void;
pub type CFMachPortRef = *mut c_void;
pub type CFTypeID = usize;
pub type CFIndex = isize;
pub type CFStringEncoding = u32;

pub const kCFStringEncodingUTF8: CFStringEncoding = 0x0800_0100;

#[repr(C)]
#[derive(Debug, Clone, Copy, Default)]
pub struct CFRange {
    pub location: CFIndex,
    pub length: CFIndex,
}

#[link(name = "CoreFoundation", kind = "framework")]
extern "C" {
    pub static kCFAllocatorDefault: CFAllocatorRef;
    pub static kCFBooleanTrue: CFBooleanRef;
    pub static kCFBooleanFalse: CFBooleanRef;
    pub static kCFTypeDictionaryKeyCallBacks: c_void;
    pub static kCFTypeDictionaryValueCallBacks: c_void;
    pub static kCFRunLoopCommonModes: CFStringRef;

    pub fn CFRelease(cf: CFTypeRef);
    pub fn CFRetain(cf: CFTypeRef) -> CFTypeRef;
    pub fn CFGetTypeID(cf: CFTypeRef) -> CFTypeID;

    pub fn CFStringGetTypeID() -> CFTypeID;
    pub fn CFStringCreateWithBytes(
        alloc: CFAllocatorRef,
        bytes: *const u8,
        num_bytes: CFIndex,
        encoding: CFStringEncoding,
        is_external_representation: u8,
    ) -> CFStringRef;
    pub fn CFStringGetLength(the_string: CFStringRef) -> CFIndex;
    pub fn CFStringGetMaximumSizeForEncoding(
        length: CFIndex,
        encoding: CFStringEncoding,
    ) -> CFIndex;
    pub fn CFStringGetCString(
        the_string: CFStringRef,
        buffer: *mut c_char,
        buffer_size: CFIndex,
        encoding: CFStringEncoding,
    ) -> u8;

    pub fn CFBooleanGetTypeID() -> CFTypeID;
    pub fn CFBooleanGetValue(boolean: CFBooleanRef) -> u8;

    pub fn CFDictionaryCreate(
        allocator: CFAllocatorRef,
        keys: *const *const c_void,
        values: *const *const c_void,
        num_values: CFIndex,
        key_callbacks: *const c_void,
        value_callbacks: *const c_void,
    ) -> CFDictionaryRef;

    pub fn CFMachPortCreateRunLoopSource(
        allocator: CFAllocatorRef,
        port: CFMachPortRef,
        order: CFIndex,
    ) -> CFRunLoopSourceRef;
    pub fn CFMachPortInvalidate(port: CFMachPortRef);

    pub fn CFRunLoopGetCurrent() -> CFRunLoopRef;
    pub fn CFRunLoopAddSource(
        rl: CFRunLoopRef,
        source: CFRunLoopSourceRef,
        mode: CFStringRef,
    );
    pub fn CFRunLoopRemoveSource(
        rl: CFRunLoopRef,
        source: CFRunLoopSourceRef,
        mode: CFStringRef,
    );
    pub fn CFRunLoopRun();
    pub fn CFRunLoopStop(rl: CFRunLoopRef);
}

/// Owned CoreFoundation object reference that calls `CFRelease` on drop.
pub struct CfRef(CFTypeRef);

impl CfRef {
    /// Wrap a non-null owned CF reference (from a `Create` or `Copy` API).
    pub unsafe fn from_owned(ptr: CFTypeRef) -> Option<Self> {
        if ptr.is_null() {
            None
        } else {
            Some(Self(ptr))
        }
    }

    pub fn as_ptr(&self) -> CFTypeRef {
        self.0
    }

    pub fn as_mut_ptr(&self) -> *mut c_void {
        self.0 as *mut c_void
    }
}

impl Drop for CfRef {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe {
                CFRelease(self.0);
            }
        }
    }
}

/// Create an owned `CFString` from a Rust `&str`.
pub fn cf_string_from_str(s: &str) -> Option<CfRef> {
    unsafe {
        let ptr = CFStringCreateWithBytes(
            kCFAllocatorDefault,
            s.as_ptr(),
            s.len() as CFIndex,
            kCFStringEncodingUTF8,
            0,
        );
        CfRef::from_owned(ptr)
    }
}

/// Convert a `CFTypeRef` to a Rust `String` if it is a `CFString`.
pub unsafe fn cf_type_to_string(cf: CFTypeRef) -> Option<String> {
    if cf.is_null() || CFGetTypeID(cf) != CFStringGetTypeID() {
        return None;
    }
    let len = CFStringGetLength(cf);
    if len == 0 {
        return Some(String::new());
    }
    let max_size = CFStringGetMaximumSizeForEncoding(len, kCFStringEncodingUTF8) + 1;
    if max_size <= 0 {
        return None;
    }
    let mut buf = vec![0u8; max_size as usize];
    let ok = CFStringGetCString(
        cf,
        buf.as_mut_ptr() as *mut c_char,
        max_size,
        kCFStringEncodingUTF8,
    );
    if ok == 0 {
        return None;
    }
    let cstr = CStr::from_ptr(buf.as_ptr() as *const c_char);
    Some(cstr.to_string_lossy().into_owned())
}

/// Extract a boolean from a `CFBoolean` ref if its type matches.
pub unsafe fn cf_type_to_bool(cf: CFTypeRef) -> Option<bool> {
    if cf.is_null() || CFGetTypeID(cf) != CFBooleanGetTypeID() {
        return None;
    }
    Some(CFBooleanGetValue(cf) != 0)
}

// ============================================================================
// ApplicationServices / Accessibility (AXUIElement)
// ============================================================================

pub type AXUIElementRef = CFTypeRef;
pub type AXValueRef = CFTypeRef;
pub type AXError = i32;

pub const kAXErrorSuccess: AXError = 0;

pub const kAXValueTypeCGPoint: u32 = 1;
pub const kAXValueTypeCGSize: u32 = 2;
pub const kAXValueTypeCGRect: u32 = 3;
pub const kAXValueTypeCFRange: u32 = 4;

#[link(name = "ApplicationServices", kind = "framework")]
extern "C" {
    pub static kAXTrustedCheckOptionPrompt: CFStringRef;

    pub fn AXIsProcessTrusted() -> u8;
    pub fn AXIsProcessTrustedWithOptions(options: CFDictionaryRef) -> u8;

    pub fn AXUIElementCreateSystemWide() -> AXUIElementRef;
    pub fn AXUIElementCreateApplication(pid: i32) -> AXUIElementRef;
    pub fn AXUIElementGetPid(element: AXUIElementRef, pid: *mut i32) -> AXError;

    pub fn AXUIElementCopyAttributeValue(
        element: AXUIElementRef,
        attribute: CFStringRef,
        value: *mut CFTypeRef,
    ) -> AXError;
    pub fn AXUIElementIsAttributeSettable(
        element: AXUIElementRef,
        attribute: CFStringRef,
        settable: *mut u8,
    ) -> AXError;
    pub fn AXUIElementSetAttributeValue(
        element: AXUIElementRef,
        attribute: CFStringRef,
        value: CFTypeRef,
    ) -> AXError;
    pub fn AXUIElementCopyParameterizedAttributeValue(
        element: AXUIElementRef,
        parameterized_attribute: CFStringRef,
        parameter: CFTypeRef,
        result: *mut CFTypeRef,
    ) -> AXError;

    pub fn AXValueGetTypeID() -> CFTypeID;
    pub fn AXValueGetValue(value: AXValueRef, the_type: u32, value_ptr: *mut c_void) -> u8;
}

/// Query an AX attribute and return an owned `CfRef` on success.
pub unsafe fn ax_copy_attribute(element: AXUIElementRef, attr: &str) -> Result<CfRef, AXError> {
    let attr_cf = match cf_string_from_str(attr) {
        Some(s) => s,
        None => return Err(-25200),
    };
    let mut out: CFTypeRef = ptr::null();
    let err = AXUIElementCopyAttributeValue(element, attr_cf.as_ptr(), &mut out);
    if err != kAXErrorSuccess {
        return Err(err);
    }
    CfRef::from_owned(out).ok_or(-25212)
}

/// Query a parameterized AX attribute and return an owned `CfRef` on success.
pub unsafe fn ax_copy_parameterized_attribute(
    element: AXUIElementRef,
    attr: &str,
    param: CFTypeRef,
) -> Result<CfRef, AXError> {
    let attr_cf = match cf_string_from_str(attr) {
        Some(s) => s,
        None => return Err(-25200),
    };
    let mut out: CFTypeRef = ptr::null();
    let err = AXUIElementCopyParameterizedAttributeValue(element, attr_cf.as_ptr(), param, &mut out);
    if err != kAXErrorSuccess {
        return Err(err);
    }
    CfRef::from_owned(out).ok_or(-25212)
}

/// Check whether an AX attribute is settable on `element`.
pub unsafe fn ax_is_attribute_settable(element: AXUIElementRef, attr: &str) -> bool {
    let Some(attr_cf) = cf_string_from_str(attr) else {
        return false;
    };
    let mut settable: u8 = 0;
    let err = AXUIElementIsAttributeSettable(element, attr_cf.as_ptr(), &mut settable);
    err == kAXErrorSuccess && settable != 0
}

/// Extract a `CGRect` from an `AXValue` of type `kAXValueTypeCGRect`.
pub unsafe fn ax_value_to_cgrect(val: CFTypeRef) -> Option<CGRect> {
    if val.is_null() || CFGetTypeID(val) != AXValueGetTypeID() {
        return None;
    }
    let mut rect = CGRect::default();
    let ok = AXValueGetValue(
        val,
        kAXValueTypeCGRect,
        &mut rect as *mut CGRect as *mut c_void,
    );
    if ok != 0 {
        Some(rect)
    } else {
        None
    }
}

/// Extract a `CFRange` from an `AXValue` of type `kAXValueTypeCFRange`.
pub unsafe fn ax_value_to_cfrange(val: CFTypeRef) -> Option<CFRange> {
    if val.is_null() || CFGetTypeID(val) != AXValueGetTypeID() {
        return None;
    }
    let mut range = CFRange::default();
    let ok = AXValueGetValue(
        val,
        kAXValueTypeCFRange,
        &mut range as *mut CFRange as *mut c_void,
    );
    if ok != 0 {
        Some(range)
    } else {
        None
    }
}

// ============================================================================
// CoreGraphics
// ============================================================================

#[repr(C)]
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct CGPoint {
    pub x: f64,
    pub y: f64,
}

#[repr(C)]
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct CGSize {
    pub width: f64,
    pub height: f64,
}

#[repr(C)]
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct CGRect {
    pub origin: CGPoint,
    pub size: CGSize,
}

pub type CGDirectDisplayID = u32;
pub type CGError = i32;
pub type CGEventTapProxy = *mut c_void;
pub type CGEventRef = *mut c_void;
pub type CGEventSourceRef = *mut c_void;
pub type CGEventType = u32;
pub type CGEventMask = u64;
pub type CGEventFlags = u64;
pub type CGEventTapLocation = u32;
pub type CGEventTapPlacement = u32;
pub type CGEventTapOptions = u32;
pub type CGEventField = u32;
pub type CGEventSourceStateID = i32;
pub type CGKeyCode = u16;

pub const kCGHIDEventTap: CGEventTapLocation = 0;
pub const kCGSessionEventTap: CGEventTapLocation = 1;
pub const kCGAnnotatedSessionEventTap: CGEventTapLocation = 2;

pub const kCGHeadInsertEventTap: CGEventTapPlacement = 0;
pub const kCGEventTapOptionListenOnly: CGEventTapOptions = 0x0000_0001;

pub const kCGEventLeftMouseDown: CGEventType = 1;
pub const kCGEventLeftMouseUp: CGEventType = 2;
pub const kCGEventRightMouseDown: CGEventType = 3;
pub const kCGEventLeftMouseDragged: CGEventType = 6;
pub const kCGEventKeyDown: CGEventType = 10;
pub const kCGEventKeyUp: CGEventType = 11;
pub const kCGEventTapDisabledByTimeout: CGEventType = 0xFFFF_FFFE;
pub const kCGEventTapDisabledByUserInput: CGEventType = 0xFFFF_FFFF;

pub const kCGMouseEventClickState: CGEventField = 1;
pub const kCGKeyboardEventKeycode: CGEventField = 9;

pub const kCGEventFlagMaskShift: CGEventFlags = 0x0002_0000;
pub const kCGEventFlagMaskControl: CGEventFlags = 0x0004_0000;
pub const kCGEventFlagMaskCommand: CGEventFlags = 0x0010_0000;

pub const kCGEventSourceStateCombinedSessionState: CGEventSourceStateID = 0;
pub const kCGEventSourceStateHIDSystemState: CGEventSourceStateID = 1;

pub const kVK_ANSI_A: CGKeyCode = 0x00;
pub const kVK_ANSI_C: CGKeyCode = 0x08;
pub const kVK_ANSI_V: CGKeyCode = 0x09;
pub const kVK_Home: CGKeyCode = 0x73;
pub const kVK_End: CGKeyCode = 0x77;
pub const kVK_LeftArrow: CGKeyCode = 0x7B;
pub const kVK_RightArrow: CGKeyCode = 0x7C;
pub const kVK_DownArrow: CGKeyCode = 0x7D;
pub const kVK_UpArrow: CGKeyCode = 0x7E;

pub type CGEventTapCallBack = unsafe extern "C" fn(
    proxy: CGEventTapProxy,
    event_type: CGEventType,
    event: CGEventRef,
    user_info: *mut c_void,
) -> CGEventRef;

#[link(name = "CoreGraphics", kind = "framework")]
extern "C" {
    pub fn CGEventTapCreate(
        tap: CGEventTapLocation,
        place: CGEventTapPlacement,
        options: CGEventTapOptions,
        events_of_interest: CGEventMask,
        callback: CGEventTapCallBack,
        user_info: *mut c_void,
    ) -> CFMachPortRef;
    pub fn CGEventTapEnable(tap: CFMachPortRef, enable: bool);

    pub fn CGEventCreate(source: CGEventSourceRef) -> CGEventRef;
    pub fn CGEventGetLocation(event: CGEventRef) -> CGPoint;
    pub fn CGEventGetIntegerValueField(event: CGEventRef, field: CGEventField) -> i64;
    pub fn CGEventGetFlags(event: CGEventRef) -> CGEventFlags;

    pub fn CGEventSourceCreate(state_id: CGEventSourceStateID) -> CGEventSourceRef;
    pub fn CGEventCreateKeyboardEvent(
        source: CGEventSourceRef,
        virtual_key: CGKeyCode,
        key_down: bool,
    ) -> CGEventRef;
    pub fn CGEventSetFlags(event: CGEventRef, flags: CGEventFlags);
    pub fn CGEventPost(tap: CGEventTapLocation, event: CGEventRef);

    pub fn CGMainDisplayID() -> CGDirectDisplayID;
    pub fn CGDisplayBounds(display: CGDirectDisplayID) -> CGRect;
    pub fn CGGetDisplaysWithPoint(
        point: CGPoint,
        max_displays: u32,
        displays: *mut CGDirectDisplayID,
        matching_display_count: *mut u32,
    ) -> CGError;
}

/// Return the current global mouse location in top-left logical screen points.
pub fn current_mouse_location() -> Option<CGPoint> {
    unsafe {
        let ev = CGEventCreate(ptr::null_mut());
        let guard = CfRef::from_owned(ev as CFTypeRef)?;
        let pt = CGEventGetLocation(guard.as_mut_ptr());
        if pt.x.is_finite() && pt.y.is_finite() {
            Some(pt)
        } else {
            None
        }
    }
}

/// Return the logical `CGRect` bounds of the display containing `(x, y)`,
/// falling back to the main display if no matching display is found.
pub fn display_bounds_for_point(x: f64, y: f64) -> CGRect {
    unsafe {
        let mut display_id: CGDirectDisplayID = 0;
        let mut count: u32 = 0;
        let err = CGGetDisplaysWithPoint(CGPoint { x, y }, 1, &mut display_id, &mut count);
        if err == 0 && count > 0 {
            CGDisplayBounds(display_id)
        } else {
            CGDisplayBounds(CGMainDisplayID())
        }
    }
}

// ============================================================================
// Objective-C Runtime & AppKit Helpers
// ============================================================================

pub type ObjcId = *mut c_void;
pub type ObjcClass = *mut c_void;
pub type ObjcSel = *mut c_void;

pub const NSApplicationActivateIgnoringOtherApps: usize = 1 << 1;

#[link(name = "AppKit", kind = "framework")]
extern "C" {}

#[link(name = "objc")]
extern "C" {
    pub fn objc_getClass(name: *const c_char) -> ObjcClass;
    pub fn sel_registerName(name: *const c_char) -> ObjcSel;
    pub fn objc_msgSend();
    pub fn objc_autoreleasePoolPush() -> *mut c_void;
    pub fn objc_autoreleasePoolPop(pool: *mut c_void);

    pub fn object_getClass(obj: ObjcId) -> ObjcClass;
    pub fn object_setClass(obj: ObjcId, cls: ObjcClass) -> ObjcClass;
    pub fn class_getInstanceSize(cls: ObjcClass) -> usize;
    pub fn objc_allocateClassPair(
        superclass: ObjcClass,
        name: *const c_char,
        extra_bytes: usize,
    ) -> ObjcClass;
    pub fn objc_registerClassPair(cls: ObjcClass);
    pub fn class_addMethod(
        cls: ObjcClass,
        name: ObjcSel,
        imp: *const c_void,
        types: *const c_char,
    ) -> i8;
}

/// RAII Objective-C autorelease pool for worker threads and FFI boundaries.
pub struct AutoreleasePool(*mut c_void);

impl AutoreleasePool {
    pub fn new() -> Self {
        Self(unsafe { objc_autoreleasePoolPush() })
    }
}

impl Drop for AutoreleasePool {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe {
                objc_autoreleasePoolPop(self.0);
            }
        }
    }
}

/// RAII wrapper for an Objective-C object created via `alloc`/`init` (calls `release` on drop).
pub struct ObjcOwned(ObjcId);

impl ObjcOwned {
    pub unsafe fn from_owned(ptr: ObjcId) -> Option<Self> {
        if ptr.is_null() {
            None
        } else {
            Some(Self(ptr))
        }
    }

    pub fn as_ptr(&self) -> ObjcId {
        self.0
    }
}

impl Drop for ObjcOwned {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe {
                msg_send_void0(self.0, sel("release"));
            }
        }
    }
}

#[inline]
pub unsafe fn class(name: &str) -> ObjcClass {
    let c = CString::new(name).expect("class name contains NUL");
    objc_getClass(c.as_ptr())
}

#[inline]
pub unsafe fn sel(name: &str) -> ObjcSel {
    let c = CString::new(name).expect("selector contains NUL");
    sel_registerName(c.as_ptr())
}

#[inline]
pub unsafe fn msg_send_id0(obj: ObjcId, selector: ObjcSel) -> ObjcId {
    let f: unsafe extern "C" fn(ObjcId, ObjcSel) -> ObjcId =
        std::mem::transmute(objc_msgSend as *const c_void);
    f(obj, selector)
}

#[inline]
pub unsafe fn msg_send_id1(obj: ObjcId, selector: ObjcSel, a1: ObjcId) -> ObjcId {
    let f: unsafe extern "C" fn(ObjcId, ObjcSel, ObjcId) -> ObjcId =
        std::mem::transmute(objc_msgSend as *const c_void);
    f(obj, selector, a1)
}

#[inline]
pub unsafe fn msg_send_id1_i32(obj: ObjcId, selector: ObjcSel, a1: i32) -> ObjcId {
    let f: unsafe extern "C" fn(ObjcId, ObjcSel, i32) -> ObjcId =
        std::mem::transmute(objc_msgSend as *const c_void);
    f(obj, selector, a1)
}

#[inline]
pub unsafe fn msg_send_id1_usize(obj: ObjcId, selector: ObjcSel, a1: usize) -> ObjcId {
    let f: unsafe extern "C" fn(ObjcId, ObjcSel, usize) -> ObjcId =
        std::mem::transmute(objc_msgSend as *const c_void);
    f(obj, selector, a1)
}

#[inline]
pub unsafe fn msg_send_id2_ptr_usize(
    obj: ObjcId,
    selector: ObjcSel,
    a1: *const c_void,
    a2: usize,
) -> ObjcId {
    let f: unsafe extern "C" fn(ObjcId, ObjcSel, *const c_void, usize) -> ObjcId =
        std::mem::transmute(objc_msgSend as *const c_void);
    f(obj, selector, a1, a2)
}

#[inline]
pub unsafe fn msg_send_id3_ptr_usize_usize(
    obj: ObjcId,
    selector: ObjcSel,
    a1: *const c_void,
    a2: usize,
    a3: usize,
) -> ObjcId {
    let f: unsafe extern "C" fn(ObjcId, ObjcSel, *const c_void, usize, usize) -> ObjcId =
        std::mem::transmute(objc_msgSend as *const c_void);
    f(obj, selector, a1, a2, a3)
}

#[inline]
pub unsafe fn msg_send_bool1(obj: ObjcId, selector: ObjcSel, a1: ObjcId) -> bool {
    let f: unsafe extern "C" fn(ObjcId, ObjcSel, ObjcId) -> i8 =
        std::mem::transmute(objc_msgSend as *const c_void);
    f(obj, selector, a1) != 0
}

#[inline]
pub unsafe fn msg_send_bool1_usize(obj: ObjcId, selector: ObjcSel, a1: usize) -> bool {
    let f: unsafe extern "C" fn(ObjcId, ObjcSel, usize) -> i8 =
        std::mem::transmute(objc_msgSend as *const c_void);
    f(obj, selector, a1) != 0
}

#[inline]
pub unsafe fn msg_send_bool2(obj: ObjcId, selector: ObjcSel, a1: ObjcId, a2: ObjcId) -> bool {
    let f: unsafe extern "C" fn(ObjcId, ObjcSel, ObjcId, ObjcId) -> i8 =
        std::mem::transmute(objc_msgSend as *const c_void);
    f(obj, selector, a1, a2) != 0
}

#[inline]
pub unsafe fn msg_send_usize0(obj: ObjcId, selector: ObjcSel) -> usize {
    let f: unsafe extern "C" fn(ObjcId, ObjcSel) -> usize =
        std::mem::transmute(objc_msgSend as *const c_void);
    f(obj, selector)
}

#[inline]
pub unsafe fn msg_send_isize0(obj: ObjcId, selector: ObjcSel) -> isize {
    let f: unsafe extern "C" fn(ObjcId, ObjcSel) -> isize =
        std::mem::transmute(objc_msgSend as *const c_void);
    f(obj, selector)
}

#[inline]
pub unsafe fn msg_send_i32_0(obj: ObjcId, selector: ObjcSel) -> i32 {
    let f: unsafe extern "C" fn(ObjcId, ObjcSel) -> i32 =
        std::mem::transmute(objc_msgSend as *const c_void);
    f(obj, selector)
}

#[inline]
pub unsafe fn msg_send_ptr0(obj: ObjcId, selector: ObjcSel) -> *const c_void {
    let f: unsafe extern "C" fn(ObjcId, ObjcSel) -> *const c_void =
        std::mem::transmute(objc_msgSend as *const c_void);
    f(obj, selector)
}

#[inline]
pub unsafe fn msg_send_void0(obj: ObjcId, selector: ObjcSel) {
    let f: unsafe extern "C" fn(ObjcId, ObjcSel) =
        std::mem::transmute(objc_msgSend as *const c_void);
    f(obj, selector);
}

#[inline]
pub unsafe fn msg_send_void1(obj: ObjcId, selector: ObjcSel, a1: ObjcId) {
    let f: unsafe extern "C" fn(ObjcId, ObjcSel, ObjcId) =
        std::mem::transmute(objc_msgSend as *const c_void);
    f(obj, selector, a1);
}

#[inline]
pub unsafe fn msg_send_void1_bool(obj: ObjcId, selector: ObjcSel, a1: bool) {
    let f: unsafe extern "C" fn(ObjcId, ObjcSel, i8) =
        std::mem::transmute(objc_msgSend as *const c_void);
    f(obj, selector, if a1 { 1 } else { 0 });
}

#[inline]
pub unsafe fn msg_send_void1_usize(obj: ObjcId, selector: ObjcSel, a1: usize) {
    let f: unsafe extern "C" fn(ObjcId, ObjcSel, usize) =
        std::mem::transmute(objc_msgSend as *const c_void);
    f(obj, selector, a1);
}

#[inline]
pub unsafe fn msg_send_void1_isize(obj: ObjcId, selector: ObjcSel, a1: isize) {
    let f: unsafe extern "C" fn(ObjcId, ObjcSel, isize) =
        std::mem::transmute(objc_msgSend as *const c_void);
    f(obj, selector, a1);
}

/// Create an owned `NSString` from a Rust `&str`.
pub unsafe fn nsstring_from_str(s: &str) -> Option<ObjcOwned> {
    const NS_UTF8_STRING_ENCODING: usize = 4;
    let ns_string_cls = class("NSString");
    if ns_string_cls.is_null() {
        return None;
    }
    let alloc = msg_send_id0(ns_string_cls, sel("alloc"));
    if alloc.is_null() {
        return None;
    }
    let obj = msg_send_id3_ptr_usize_usize(
        alloc,
        sel("initWithBytes:length:encoding:"),
        s.as_ptr() as *const c_void,
        s.len(),
        NS_UTF8_STRING_ENCODING,
    );
    ObjcOwned::from_owned(obj)
}

/// Convert an `NSString*` (may be null) into a Rust `String`.
pub unsafe fn nsstring_to_string(ns_str: ObjcId) -> Option<String> {
    if ns_str.is_null() {
        return None;
    }
    let utf8_ptr = msg_send_ptr0(ns_str, sel("UTF8String")) as *const c_char;
    if utf8_ptr.is_null() {
        return None;
    }
    Some(CStr::from_ptr(utf8_ptr).to_string_lossy().into_owned())
}

/// Frontmost macOS application metadata retrieved via `NSWorkspace`.
#[derive(Debug, Clone)]
pub struct FrontmostApp {
    pub pid: i32,
    pub bundle_id: Option<String>,
    pub app_name: Option<String>,
}

/// Query `[NSWorkspace sharedWorkspace].frontmostApplication`.
pub fn frontmost_application() -> Option<FrontmostApp> {
    let _pool = AutoreleasePool::new();
    unsafe {
        let ws_cls = class("NSWorkspace");
        if ws_cls.is_null() {
            return None;
        }
        let ws = msg_send_id0(ws_cls, sel("sharedWorkspace"));
        if ws.is_null() {
            return None;
        }
        let app = msg_send_id0(ws, sel("frontmostApplication"));
        if app.is_null() {
            return None;
        }
        let pid = msg_send_i32_0(app, sel("processIdentifier"));
        let bundle_id = nsstring_to_string(msg_send_id0(app, sel("bundleIdentifier")));
        let app_name = nsstring_to_string(msg_send_id0(app, sel("localizedName")));
        Some(FrontmostApp {
            pid,
            bundle_id,
            app_name,
        })
    }
}

/// Query app metadata for a specific PID via `[NSRunningApplication runningApplicationWithProcessIdentifier:]`.
pub fn running_application_info(pid: i32) -> Option<FrontmostApp> {
    if pid <= 0 {
        return None;
    }
    let _pool = AutoreleasePool::new();
    unsafe {
        let cls = class("NSRunningApplication");
        if cls.is_null() {
            return None;
        }
        let app = msg_send_id1_i32(cls, sel("runningApplicationWithProcessIdentifier:"), pid);
        if app.is_null() {
            return None;
        }
        let bundle_id = nsstring_to_string(msg_send_id0(app, sel("bundleIdentifier")));
        let app_name = nsstring_to_string(msg_send_id0(app, sel("localizedName")));
        Some(FrontmostApp {
            pid,
            bundle_id,
            app_name,
        })
    }
}

/// Return the live WindowServer `AXFocusedApplication` PID via Mach IPC (never stale).
pub fn live_focused_application_pid() -> Option<i32> {
    unsafe {
        let sys_wide = CfRef::from_owned(AXUIElementCreateSystemWide())?;
        let app_el = ax_copy_attribute(sys_wide.as_ptr(), "AXFocusedApplication").ok()?;
        let mut pid: i32 = 0;
        let _ = AXUIElementGetPid(app_el.as_ptr(), &mut pid);
        (pid > 0).then_some(pid)
    }
}

/// Bring a previously focused target application back to the front cleanly on both
/// macOS 12–13 and macOS 14+ (Sonoma / Sequoia / Tahoe cooperative activation).
///
/// On macOS 14+, `[NSRunningApplication activateWithOptions:]` is ignored unless the
/// currently active application explicitly yields activation first via
/// `[NSApp yieldActivationToApplication:]`.
pub fn activate_application_pid(pid: i32) -> bool {
    if pid <= 0 {
        return false;
    }
    let _pool = AutoreleasePool::new();
    unsafe {
        let cls = class("NSRunningApplication");
        if cls.is_null() {
            return false;
        }
        let target_app =
            msg_send_id1_i32(cls, sel("runningApplicationWithProcessIdentifier:"), pid);
        if target_app.is_null() {
            return false;
        }

        // macOS 14+ cooperative activation: yield activation from NSApp to target_app first.
        let ns_app_cls = class("NSApplication");
        if !ns_app_cls.is_null() {
            let ns_app = msg_send_id0(ns_app_cls, sel("sharedApplication"));
            if !ns_app.is_null() {
                let yield_sel = sel("yieldActivationToApplication:");
                if msg_send_bool1(ns_app, sel("respondsToSelector:"), yield_sel) {
                    msg_send_void1(ns_app, yield_sel, target_app);
                }
            }
        }

        msg_send_bool1_usize(
            target_app,
            sel("activateWithOptions:"),
            NSApplicationActivateIgnoringOtherApps,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cf_string_roundtrips_utf8_and_unicode() {
        let samples = [
            "",
            "hello world",
            "¡Hola! ¿Cómo estás? — Itzamná ✨",
            "line 1\nline 2\ttab",
        ];
        for sample in samples {
            let cf = cf_string_from_str(sample).expect("CFString creation");
            let out = unsafe { cf_type_to_string(cf.as_ptr()) };
            assert_eq!(out.as_deref(), Some(sample));
        }
    }

    #[test]
    fn nsstring_roundtrips_utf8_and_unicode() {
        let _pool = AutoreleasePool::new();
        let samples = [
            "",
            "hello world",
            "¡Hola! ¿Cómo estás? — Itzamná ✨",
            "line 1\nline 2",
        ];
        for sample in samples {
            unsafe {
                let ns = nsstring_from_str(sample).expect("NSString creation");
                let out = nsstring_to_string(ns.as_ptr());
                assert_eq!(out.as_deref(), Some(sample));
            }
        }
    }
}
