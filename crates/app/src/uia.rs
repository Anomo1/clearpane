//! What screen readers and other helpers see: the same list of controls that mouse and keyboard work from.
#![allow(non_upper_case_globals)] // Windows' own names
use crate::act::Act;
use crate::ui::{Role, Widget};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use windows::core::{implement, IUnknownImpl, Interface, Result, BOOL, BSTR, IUnknown, PCWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::ClientToScreen;
use windows::Win32::System::Com::SAFEARRAY;
use windows::Win32::System::Ole::{SafeArrayCreateVector, SafeArrayPutElement};
use windows::Win32::System::Variant::{VARIANT, VT_I4};
use windows::Win32::UI::Accessibility::*;

#[allow(dead_code)] // text fields come with the editor
pub enum Wish { Do(Act), Focus(Act), Slide(Act, f64), Text(Act, String) }
#[derive(Default)]
pub struct Seen { pub list: Vec<Widget>, pub focus: Option<Act>, pub title: String, pub texts: Vec<(Act, String)> }
type Send_ = Box<dyn Fn(Wish) + Send + Sync>;
pub struct Shared { hwnd: usize, pub seen: Mutex<Seen>, wish: Send_, /// milliseconds since start when someone last asked
    asked: AtomicU64, t0: std::time::Instant }
pub struct Uia { pub shared: Arc<Shared>, root: IRawElementProviderSimple, focus: Option<Act> }

impl Uia {
    pub fn new(hwnd: HWND, wish: impl Fn(Wish) + Send + Sync + 'static) -> Uia {
        let shared = Arc::new(Shared { hwnd: hwnd.0 as usize, seen: Mutex::default(), wish: Box::new(wish), asked: AtomicU64::new(0), t0: std::time::Instant::now() });
        Uia { root: Root(shared.clone()).into(), shared, focus: None }
    }
    /// Answer to WM_GETOBJECT.
    pub fn object(&self, wp: WPARAM, lp: LPARAM) -> LRESULT { self.shared.touch(); unsafe { UiaReturnRawElementProvider(HWND(self.shared.hwnd as _), wp, lp, &self.root) } }
    /// Someone looked at our controls in the last seconds, so they should not fade away.
    pub fn watched(&self) -> bool { let a = self.shared.asked.load(Ordering::Relaxed); a > 0 && self.shared.t0.elapsed().as_millis() as u64 - a < 15_000 }
    pub fn update(&mut self, list: &[Widget], focus: &Option<Act>, title: &str, texts: Vec<(Act, String)>) {
        if !listening() && !self.watched() { return; }
        let same = { let mut s = self.shared.seen.lock().unwrap(); let same = s.list.len() == list.len() && s.list.iter().zip(list).all(|(a, b)| a.act == b.act && a.name == b.name); s.list = list.to_vec(); s.focus = focus.clone(); s.title = title.into(); s.texts = texts; same };
        unsafe {
            if !same { let _ = UiaRaiseStructureChangedEvent(&self.root, StructureChangeType_ChildrenInvalidated, std::ptr::null_mut(), 0); }
            if *focus != self.focus { self.focus = focus.clone(); if let Some(a) = focus { let n: IRawElementProviderSimple = Node(self.shared.clone(), a.clone()).into(); let _ = UiaRaiseAutomationEvent(&n, UIA_AutomationFocusChangedEventId); } }
        }
    }
    /// Read aloud what a message says.
    pub fn say(&self, s: &str) { if listening() { unsafe { let _ = UiaRaiseNotificationEvent(&self.root, NotificationKind_Other, NotificationProcessing_MostRecent, &BSTR::from(s), &BSTR::from("toast")); } } }
}
/// Does any helper on this PC wait for news?
fn listening() -> bool { unsafe { UiaClientsAreListening().as_bool() } }
impl Shared {
    fn touch(&self) { self.asked.store(self.t0.elapsed().as_millis() as u64 + 1, Ordering::Relaxed); }
    fn rect(&self, x: f32, y: f32, w: f32, h: f32) -> UiaRect { let mut p = POINT { x: x as i32, y: y as i32 }; unsafe { let _ = ClientToScreen(HWND(self.hwnd as _), &mut p); } UiaRect { left: p.x as f64, top: p.y as f64, width: w as f64, height: h as f64 } }
    /// Two buttons that do the same count once, otherwise going from one to the next would run in a circle.
    fn items(&self) -> Vec<Widget> { let s = self.seen.lock().unwrap(); let mut v: Vec<Widget> = vec![]; for w in &s.list { if w.r.h > 0.0 && !v.iter().any(|x| same(x, &w.act, &w.name)) { v.push(w.clone()); } } v }
}
fn same(w: &Widget, a: &Act, name: &str) -> bool { w.act == *a && (*a != Act::Nothing || w.name == name) }
fn none<T>() -> Result<T> { Err(windows::core::Error::empty()) }

#[implement(IRawElementProviderSimple, IRawElementProviderFragment, IRawElementProviderFragmentRoot)]
struct Root(Arc<Shared>);
#[allow(non_snake_case)]
impl IRawElementProviderSimple_Impl for Root_Impl {
    fn ProviderOptions(&self) -> Result<ProviderOptions> { Ok(ProviderOptions_ServerSideProvider) }
    fn GetPatternProvider(&self, _: UIA_PATTERN_ID) -> Result<IUnknown> { none() }
    fn GetPropertyValue(&self, id: UIA_PROPERTY_ID) -> Result<VARIANT> {
        self.0.touch();
        Ok(match id { UIA_NamePropertyId => VARIANT::from(BSTR::from(self.0.seen.lock().unwrap().title.as_str())), UIA_ControlTypePropertyId => VARIANT::from(UIA_PaneControlTypeId.0), UIA_IsKeyboardFocusablePropertyId => VARIANT::from(true), _ => VARIANT::default() })
    }
    fn HostRawElementProvider(&self) -> Result<IRawElementProviderSimple> { unsafe { UiaHostProviderFromHwnd(HWND(self.0.hwnd as _)) } }
}
#[allow(non_snake_case)]
impl IRawElementProviderFragment_Impl for Root_Impl {
    fn Navigate(&self, d: NavigateDirection) -> Result<IRawElementProviderFragment> {
        self.0.touch();
        let v = self.0.items();
        let w = match d { NavigateDirection_FirstChild => v.into_iter().next(), NavigateDirection_LastChild => v.into_iter().last(), _ => None };
        w.map_or_else(none, |w| Ok(node(&self.0, w)))
    }
    fn GetRuntimeId(&self) -> Result<*mut SAFEARRAY> { none() }
    fn BoundingRectangle(&self) -> Result<UiaRect> { Ok(UiaRect::default()) }
    fn GetEmbeddedFragmentRoots(&self) -> Result<*mut SAFEARRAY> { none() }
    fn SetFocus(&self) -> Result<()> { Ok(()) }
    fn FragmentRoot(&self) -> Result<IRawElementProviderFragmentRoot> { Ok(self.to_interface()) }
}
#[allow(non_snake_case)]
impl IRawElementProviderFragmentRoot_Impl for Root_Impl {
    fn ElementProviderFromPoint(&self, x: f64, y: f64) -> Result<IRawElementProviderFragment> {
        self.0.touch();
        let o = self.0.rect(0.0, 0.0, 0.0, 0.0);
        self.0.items().into_iter().rev().find(|w| w.r.has((x - o.left, y - o.top))).map_or_else(|| Ok(self.to_interface()), |w| Ok(node(&self.0, w)))
    }
    fn GetFocus(&self) -> Result<IRawElementProviderFragment> { let f = self.0.seen.lock().unwrap().focus.clone(); self.0.items().into_iter().find(|w| Some(&w.act) == f.as_ref()).map_or_else(none, |w| Ok(node(&self.0, w))) }
}

fn node(s: &Arc<Shared>, w: Widget) -> IRawElementProviderFragment { if w.act == Act::Nothing { Label(s.clone(), w).into() } else { Node(s.clone(), w.act).into() } }

/// Plain words.
#[implement(IRawElementProviderSimple, IRawElementProviderFragment)]
struct Label(Arc<Shared>, Widget);
#[implement(IRawElementProviderSimple, IRawElementProviderFragment, IInvokeProvider, IToggleProvider, IRangeValueProvider, IValueProvider)]
struct Node(Arc<Shared>, Act);
impl Node { fn w(&self) -> Result<Widget> { self.0.touch(); self.0.items().into_iter().find(|w| w.act == self.1).ok_or_else(|| windows::core::Error::from_hresult(windows::core::HRESULT(UIA_E_ELEMENTNOTAVAILABLE as i32))) } }

fn step(s: &Arc<Shared>, a: &Act, name: &str, d: NavigateDirection) -> Result<IRawElementProviderFragment> {
    s.touch();
    if d == NavigateDirection_Parent { return Ok(Root(s.clone()).into()); }
    let v = s.items();
    let i = v.iter().position(|w| same(w, a, name)).ok_or_else(windows::core::Error::empty)?;
    let j = match d { NavigateDirection_NextSibling => i + 1, NavigateDirection_PreviousSibling if i > 0 => i - 1, _ => return none() };
    v.into_iter().nth(j).map_or_else(none, |w| Ok(node(s, w)))
}
/// A number that stays the same for the same control.
fn id(a: &Act, name: &str) -> Result<*mut SAFEARRAY> {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    format!("{a:?}{}", if *a == Act::Nothing { name } else { "" }).hash(&mut h);
    unsafe {
        let s = SafeArrayCreateVector(VT_I4, 0, 2);
        if s.is_null() { return Err(E_OUTOFMEMORY.into()); }
        for (i, v) in [UiaAppendRuntimeId as i32, (h.finish() & 0x7fff_ffff) as i32].iter().enumerate() { SafeArrayPutElement(s, &(i as i32), v as *const i32 as _)?; }
        Ok(s)
    }
}
#[allow(non_snake_case)]
impl IRawElementProviderSimple_Impl for Label_Impl {
    fn ProviderOptions(&self) -> Result<ProviderOptions> { Ok(ProviderOptions_ServerSideProvider) }
    fn GetPatternProvider(&self, _: UIA_PATTERN_ID) -> Result<IUnknown> { none() }
    fn GetPropertyValue(&self, id: UIA_PROPERTY_ID) -> Result<VARIANT> { self.0.touch(); Ok(match id { UIA_NamePropertyId => VARIANT::from(BSTR::from(self.1.name.as_str())), UIA_ControlTypePropertyId => VARIANT::from(UIA_TextControlTypeId.0), _ => VARIANT::default() }) }
    fn HostRawElementProvider(&self) -> Result<IRawElementProviderSimple> { none() }
}
#[allow(non_snake_case)]
impl IRawElementProviderFragment_Impl for Label_Impl {
    fn Navigate(&self, d: NavigateDirection) -> Result<IRawElementProviderFragment> { step(&self.0, &self.1.act, &self.1.name, d) }
    fn GetRuntimeId(&self) -> Result<*mut SAFEARRAY> { id(&self.1.act, &self.1.name) }
    fn BoundingRectangle(&self) -> Result<UiaRect> { let r = self.1.r; Ok(self.0.rect(r.x, r.y, r.w, r.h)) }
    fn GetEmbeddedFragmentRoots(&self) -> Result<*mut SAFEARRAY> { none() }
    fn SetFocus(&self) -> Result<()> { Ok(()) }
    fn FragmentRoot(&self) -> Result<IRawElementProviderFragmentRoot> { Ok(Root(self.0.clone()).into()) }
}
#[allow(non_snake_case)]
impl IRawElementProviderSimple_Impl for Node_Impl {
    fn ProviderOptions(&self) -> Result<ProviderOptions> { Ok(ProviderOptions_ServerSideProvider) }
    fn GetPatternProvider(&self, p: UIA_PATTERN_ID) -> Result<IUnknown> {
        let r = self.w()?.role;
        let me: IRawElementProviderSimple = self.to_interface();
        match (p, r) {
            (UIA_InvokePatternId, Role::Button | Role::Menu | Role::Tab) => me.cast::<IInvokeProvider>()?.cast(),
            (UIA_TogglePatternId, Role::Toggle) => me.cast::<IToggleProvider>()?.cast(),
            (UIA_RangeValuePatternId, Role::Slider) => me.cast::<IRangeValueProvider>()?.cast(),
            (UIA_ValuePatternId, Role::Edit) => me.cast::<IValueProvider>()?.cast(),
            _ => none(),
        }
    }
    fn GetPropertyValue(&self, id: UIA_PROPERTY_ID) -> Result<VARIANT> {
        let w = self.w()?;
        Ok(match id {
            UIA_NamePropertyId => VARIANT::from(BSTR::from(w.name.as_str())),
            UIA_ControlTypePropertyId => VARIANT::from(match w.role { Role::Button | Role::Toggle => UIA_ButtonControlTypeId, Role::Menu => UIA_MenuItemControlTypeId, Role::Slider => UIA_SliderControlTypeId, Role::Edit => UIA_EditControlTypeId, Role::Tab => UIA_TabItemControlTypeId, Role::Text => UIA_TextControlTypeId }.0),
            UIA_IsEnabledPropertyId => VARIANT::from(w.enabled),
            UIA_IsKeyboardFocusablePropertyId => VARIANT::from(w.enabled && w.role != Role::Text),
            UIA_HasKeyboardFocusPropertyId => VARIANT::from(self.0.seen.lock().unwrap().focus.as_ref() == Some(&self.1)),
            UIA_AcceleratorKeyPropertyId if !w.key.is_empty() => VARIANT::from(BSTR::from(w.key)),
            UIA_IsContentElementPropertyId | UIA_IsControlElementPropertyId => VARIANT::from(true),
            _ => VARIANT::default(),
        })
    }
    fn HostRawElementProvider(&self) -> Result<IRawElementProviderSimple> { none() }
}
#[allow(non_snake_case)]
impl IRawElementProviderFragment_Impl for Node_Impl {
    fn Navigate(&self, d: NavigateDirection) -> Result<IRawElementProviderFragment> { step(&self.0, &self.1, "", d) }
    fn GetRuntimeId(&self) -> Result<*mut SAFEARRAY> { id(&self.1, "") }
    fn BoundingRectangle(&self) -> Result<UiaRect> { let r = self.w()?.r; Ok(self.0.rect(r.x, r.y, r.w, r.h)) }
    fn GetEmbeddedFragmentRoots(&self) -> Result<*mut SAFEARRAY> { none() }
    fn SetFocus(&self) -> Result<()> { (self.0.wish)(Wish::Focus(self.1.clone())); Ok(()) }
    fn FragmentRoot(&self) -> Result<IRawElementProviderFragmentRoot> { Ok(Root(self.0.clone()).into()) }
}
#[allow(non_snake_case)]
impl IInvokeProvider_Impl for Node_Impl { fn Invoke(&self) -> Result<()> { if !self.w()?.enabled { return Err(windows::core::Error::from_hresult(windows::core::HRESULT(UIA_E_ELEMENTNOTENABLED as i32))); } (self.0.wish)(Wish::Do(self.1.clone())); Ok(()) } }
#[allow(non_snake_case)]
impl IToggleProvider_Impl for Node_Impl { fn Toggle(&self) -> Result<()> { (self.0.wish)(Wish::Do(self.1.clone())); Ok(()) } fn ToggleState(&self) -> Result<ToggleState> { Ok(if self.w()?.on { ToggleState_On } else { ToggleState_Off }) } }
#[allow(non_snake_case)]
impl IRangeValueProvider_Impl for Node_Impl {
    fn SetValue(&self, v: f64) -> Result<()> { (self.0.wish)(Wish::Slide(self.1.clone(), (v / 100.0).clamp(0.0, 1.0))); Ok(()) }
    fn Value(&self) -> Result<f64> { Ok(self.w()?.value as f64 * 100.0) }
    fn IsReadOnly(&self) -> Result<BOOL> { Ok(false.into()) }
    fn Maximum(&self) -> Result<f64> { Ok(100.0) }
    fn Minimum(&self) -> Result<f64> { Ok(0.0) }
    fn LargeChange(&self) -> Result<f64> { Ok(10.0) }
    fn SmallChange(&self) -> Result<f64> { Ok(1.0) }
}
#[allow(non_snake_case)]
impl IValueProvider_Impl for Node_Impl {
    fn SetValue(&self, v: &PCWSTR) -> Result<()> { (self.0.wish)(Wish::Text(self.1.clone(), unsafe { v.to_string().unwrap_or_default() })); Ok(()) }
    fn Value(&self) -> Result<BSTR> { let s = self.0.seen.lock().unwrap(); Ok(BSTR::from(s.texts.iter().find(|t| t.0 == self.1).map_or("", |t| t.1.as_str()))) }
    fn IsReadOnly(&self) -> Result<BOOL> { Ok(false.into()) }
}
