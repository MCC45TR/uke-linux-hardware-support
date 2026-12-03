// SPDX-License-Identifier: MIT

use std::cell::RefCell;
use std::collections::HashMap;
use std::ffi::{c_char, c_int, c_uint, c_ulong, c_void, CStr, CString};
use std::mem::{align_of, size_of};
use std::ptr::{null, null_mut, NonNull};
use std::sync::OnceLock;

type Type = usize;
type Callback = unsafe extern "C" fn();
type Enable = unsafe extern "C" fn(*mut c_void, *mut c_void);
type Fold = unsafe extern "C" fn(*const c_void, *mut c_void, *mut c_void) -> c_int;
type SettingsChanged = unsafe extern "C" fn(*mut c_void, *const c_char, *mut c_void, *mut c_void);
const BOOL: Type = 5 << 2;
const STRING: Type = 16 << 2;
const RUN_LAST_ACTION: c_uint = (1 << 1) | (1 << 5);
const ENABLED: c_uint = 1;
const PORT_INPUT: c_int = 0;
const NODE_RUNNING: c_int = 3;
const NODE_FEATURES: c_uint = c_uint::MAX;
const SELECTION: &CStr = c"uke.microphone.selection";

#[repr(C)]
#[derive(Default)]
struct TypeQuery {
    kind: Type,
    name: *const c_char,
    class_size: c_uint,
    instance_size: c_uint,
}

#[link(name = "gobject-2.0")]
extern "C" {
    fn g_type_query(kind: Type, result: *mut TypeQuery);
    fn g_type_from_name(name: *const c_char) -> Type;
    fn g_type_register_static_simple(
        parent: Type, name: *const c_char, class_size: c_uint,
        class_init: unsafe extern "C" fn(*mut c_void, *mut c_void),
        instance_size: c_uint, instance_init: *const c_void, flags: c_uint,
    ) -> Type;
    fn g_object_new(kind: Type, first_property: *const c_char, ...) -> *mut c_void;
    fn g_object_ref(object: *mut c_void) -> *mut c_void;
    fn g_object_unref(object: *mut c_void);
    fn g_signal_connect_data(
        object: *mut c_void, name: *const c_char, handler: Callback, data: *mut c_void,
        destroy: *const c_void, flags: c_uint,
    ) -> c_ulong;
    fn g_signal_handler_disconnect(object: *mut c_void, id: c_ulong);
    fn g_object_get_qdata(object: *mut c_void, key: c_uint) -> *mut c_void;
    fn g_value_get_object(value: *const c_void) -> *mut c_void;
    fn g_type_check_instance_is_a(instance: *mut c_void, kind: Type) -> c_int;
    fn g_object_set_qdata_full(object: *mut c_void, key: c_uint, value: *mut c_void,
        destroy: unsafe extern "C" fn(*mut c_void));
    fn g_cclosure_new(callback: Callback, data: *mut c_void, destroy: *const c_void) -> *mut c_void;
    fn g_signal_newv(
        name: *const c_char, kind: Type, flags: c_uint, class_closure: *mut c_void,
        accumulator: *const c_void, acc_data: *mut c_void, marshaller: *const c_void,
        result: Type, count: c_uint, params: *mut Type,
    ) -> c_uint;
}

#[link(name = "glib-2.0")]
extern "C" {
    fn g_quark_from_static_string(value: *const c_char) -> c_uint;
    fn g_free(value: *mut c_void);
    fn g_strdup(value: *const c_char) -> *mut c_char;
    fn g_log(domain: *const c_char, flags: c_uint, format: *const c_char, ...);
}

#[link(name = "wireplumber-0.5")]
extern "C" {
    fn wp_object_get_type() -> Type;
    fn wp_object_get_core(object: *mut c_void) -> *mut c_void;
    fn wp_plugin_get_type() -> Type;
    fn wp_object_update_features(object: *mut c_void, activate: c_uint, deactivate: c_uint);
    fn wp_core_install_object_manager(core: *mut c_void, manager: *mut c_void);
    fn wp_object_manager_new() -> *mut c_void;
    fn wp_object_manager_is_installed(manager: *mut c_void) -> c_int;
    fn wp_object_interest_new_type(kind: Type) -> *mut c_void;
    fn wp_object_manager_add_interest_full(manager: *mut c_void, interest: *mut c_void);
    fn wp_object_manager_request_object_features(manager: *mut c_void, kind: Type, features: c_uint);
    fn wp_object_manager_new_iterator(manager: *mut c_void) -> *mut c_void;
    fn wp_node_get_type() -> Type;
    fn wp_node_get_state(node: *mut c_void, error: *mut *const c_char) -> c_int;
    fn wp_node_new_ports_iterator(node: *mut c_void) -> *mut c_void;
    fn wp_port_get_direction(port: *mut c_void) -> c_int;
    fn wp_iterator_fold(iterator: *mut c_void, callback: Fold, value: *mut c_void, data: *mut c_void) -> c_int;
    fn wp_iterator_unref(iterator: *mut c_void);
    fn wp_pipewire_object_get_properties(object: *mut c_void) -> *mut c_void;
    fn wp_properties_get(properties: *mut c_void, name: *const c_char) -> *const c_char;
    fn wp_properties_unref(properties: *mut c_void);
    fn wp_impl_module_load(core: *mut c_void, name: *const c_char, args: *const c_char,
        properties: *mut c_void) -> *mut c_void;
    fn wp_impl_module_unload(module: *mut c_void);
    fn wp_spa_json_new_wrap_stringn(data: *const c_char, length: usize) -> *mut c_void;
    fn wp_spa_json_is_array(json: *mut c_void) -> c_int;
    fn wp_spa_json_parse_string(json: *mut c_void) -> *mut c_char;
    fn wp_spa_json_unref(json: *mut c_void);
    fn wp_spa_json_parser_new_array(json: *mut c_void) -> *mut c_void;
    fn wp_spa_json_parser_get_string(parser: *mut c_void) -> *mut c_char;
    fn wp_spa_json_parser_get_json(parser: *mut c_void) -> *mut c_void;
    fn wp_spa_json_parser_unref(parser: *mut c_void);
    fn wp_settings_find(core: *mut c_void, metadata_name: *const c_char) -> *mut c_void;
    fn wp_settings_get(settings: *mut c_void, name: *const c_char) -> *mut c_void;
    fn wp_settings_subscribe(settings: *mut c_void, name: *const c_char, callback: SettingsChanged,
        data: *mut c_void) -> usize;
    fn wp_settings_unsubscribe(settings: *mut c_void, subscription: usize) -> c_int;
}

const CHANNELS: [(&str, &str); 4] = [
    ("uke-amic1", "AUX0"), ("uke-amic3", "AUX1"), ("uke-amic4", "AUX2"), ("uke-amic5", "AUX3"),
];
const TARGETS: [&CStr; CHANNELS.len()] = [
    c"uke.mic.selected.uke-amic1", c"uke.mic.selected.uke-amic3",
    c"uke.mic.selected.uke-amic4", c"uke.mic.selected.uke-amic5",
];

fn channel_index(id: &str) -> Option<usize> {
    CHANNELS.iter().position(|&(candidate, _)| candidate == id)
}

fn fitted_tag(components: &str) -> bool {
    let Some(version) = components.strip_prefix("mic:uke-4ch-v4 kernel:") else { return false };
    let Some((base, revision)) = version.split_once('-') else { return false };
    let decimal = |field: &str| !field.is_empty() && field.bytes().all(|byte| byte.is_ascii_digit());
    let mut fields = base.split('.');
    fields.by_ref().take(3).filter(|field| decimal(field)).count() == 3
        && fields.next().is_none() && decimal(revision)
}

fn fitted_array(class: &str, api: &str, name: &str, long_name: &str, tag: &str,
                channels: &str, positions: &str) -> bool {
    class == "Audio/Source" && api == "alsa"
        && (name == "POCO-Pad-X1" || long_name == "Xiaomi Pad 7")
        && fitted_tag(tag) && channels.trim().parse::<f64>() == Ok(4.0) && fitted_positions(positions)
}

fn fitted_positions(positions: &str) -> bool {
    if positions.len() > 128 || !positions.trim().ends_with(']') {
        return false;
    }
    // These objects borrow the signal's string storage only during this call.
    unsafe {
        let json = wp_spa_json_new_wrap_stringn(positions.as_ptr().cast(), positions.len());
        if json.is_null() { return false; }
        let parser = if wp_spa_json_is_array(json) != 0 { wp_spa_json_parser_new_array(json) } else { null_mut() };
        let mut fitted = false;
        if !parser.is_null() {
            fitted = CHANNELS.iter().all(|&(_, expected)| {
                let item = wp_spa_json_parser_get_string(parser);
                let matches = text(item) == expected;
                g_free(item.cast());
                matches
            });
            if fitted {
                let extra = wp_spa_json_parser_get_json(parser);
                if !extra.is_null() {
                    fitted = false;
                    wp_spa_json_unref(extra);
                }
            }
            wp_spa_json_parser_unref(parser);
        }
        wp_spa_json_unref(json);
        fitted
    }
}

fn redirects(channels: u32, role: &str, internal: bool, raw: bool) -> bool {
    !internal && !raw && role != "Production" && matches!(channels, 1 | 2)
}

fn valid_serial(serial: &str) -> bool {
    !serial.is_empty() && serial.bytes().all(|byte| byte.is_ascii_digit()) && serial.parse::<u64>().is_ok()
}

fn loopback(selection: &str, channel: &str, serial: &str) -> String {
    // The only interpolated fields are a fixed channel/name and a checked decimal serial.
    format!(r#"{{
  "audio.position": ["MONO"],
  "capture.props": {{
    "node.name": "uke.mic.capture.{selection}", "target.object": "{serial}",
    "audio.position": ["{channel}"], "audio.rate": 48000, "stream.dont-remix": true,
    "node.passive": true, "node.dont-fallback": true, "node.dont-reconnect": true,
    "uke.microphone.internal": true
  }},
  "playback.props": {{
    "node.name": "uke.mic.selected.{selection}", "media.class": "Audio/Source/Internal",
    "audio.position": ["FL", "FR"], "audio.rate": 48000,
    "node.description": "Uke selected microphone channel", "node.virtual": true,
    "node.hidden": true, "priority.session": 0, "state.restore-props": false,
    "uke.microphone.internal": true, "uke.microphone.id": "{selection}"
  }}
}}"#)
}

struct Path<M> {
    array_serial: String,
    _module: M,
}

struct Paths<M>([Option<Path<M>>; CHANNELS.len()]);

impl<M> Default for Paths<M> {
    fn default() -> Self {
        Self(std::array::from_fn(|_| None))
    }
}

impl<M> Paths<M> {
    fn reconcile(&mut self, selection: &str, array_present: bool, serial: &str, running: [bool; CHANNELS.len()],
        load: impl FnOnce(&str, &str, &str) -> Option<M>) -> bool {
        for ((path, (id, _)), recording) in self.0.iter_mut().zip(CHANNELS).zip(running) {
            if path.as_ref().is_some_and(|current| !array_present || (
                (selection != id || current.array_serial != serial) && !recording
            )) {
                // Treat disappearance of the physical array as removal, even on a running path.
                *path = None;
            }
        }
        let Some(index) = channel_index(selection) else { return true };
        let target = &mut self.0[index];
        if array_present && valid_serial(serial) && target.is_none() {
            let (id, channel) = CHANNELS[index];
            *target = load(id, channel, serial).map(|module| Path {
                array_serial: serial.to_owned(), _module: module,
            });
            return target.is_some();
        }
        true
    }

    fn has_path(&self, selection: &str, serial: &str) -> bool {
        self.0.iter().zip(CHANNELS).any(|(path, (id, _))|
            id == selection && path.as_ref().is_some_and(|path| path.array_serial == serial))
    }
}

struct Module(NonNull<c_void>);

impl Module {
    fn load(plugin: *mut c_void, selection: &str, channel: &str, serial: &str) -> Option<Self> {
        let args = CString::new(loopback(selection, channel, serial)).ok()?;
        unsafe {
            // wp_object_get_core returns a new reference.
            let core = NonNull::new(wp_object_get_core(plugin))?;
            let module = wp_impl_module_load(core.as_ptr(), c"libpipewire-module-loopback".as_ptr(),
                args.as_ptr(), null_mut());
            g_object_unref(core.as_ptr());
            NonNull::new(module).map(Self)
        }
    }
}

impl Drop for Module {
    fn drop(&mut self) {
        unsafe {
            wp_impl_module_unload(self.0.as_ptr());
            g_object_unref(self.0.as_ptr());
        }
    }
}

#[derive(Default)]
struct State {
    observer: Option<Observer>,
    paths: Paths<Module>,
}

type PluginState = RefCell<State>;

fn state_key() -> c_uint {
    unsafe { g_quark_from_static_string(c"uke-microphone-paths".as_ptr()) }
}

/// The pointer is owned by the current live plugin and used only on its control thread.
unsafe fn plugin_state<'a>(plugin: *mut c_void) -> Option<&'a PluginState> {
    unsafe { g_object_get_qdata(plugin, state_key()).cast::<PluginState>().as_ref() }
}

unsafe extern "C" fn drop_state(raw: *mut c_void) {
    drop(unsafe { Box::from_raw(raw.cast::<PluginState>()) });
}

// GObject keeps the string parameters alive for the whole signal callback.
unsafe fn text<'a>(value: *const c_char) -> &'a str {
    if value.is_null() { "" } else { unsafe { CStr::from_ptr(value) }.to_str().unwrap_or("") }
}

struct Properties(NonNull<c_void>);

impl Properties {
    // Node is kept alive by the caller throughout this synchronous WirePlumber event.
    unsafe fn new(node: *mut c_void) -> Option<Self> {
        if node.is_null() || unsafe { g_type_check_instance_is_a(node, wp_node_get_type()) } == 0 {
            return None;
        }
        NonNull::new(unsafe { wp_pipewire_object_get_properties(node) }).map(Self)
    }

    fn get(&self, name: &CStr) -> &str {
        unsafe { text(wp_properties_get(self.0.as_ptr(), name.as_ptr())) }
    }

    fn is_fitted_array(&self) -> bool {
        fitted_array(self.get(c"media.class"), self.get(c"device.api"), self.get(c"alsa.card_name"),
            self.get(c"alsa.long_card_name"), self.get(c"alsa.components"), self.get(c"audio.channels"),
            self.get(c"audio.position"))
    }
}

impl Drop for Properties {
    fn drop(&mut self) {
        unsafe { wp_properties_unref(self.0.as_ptr()) }
    }
}

struct Graph {
    array: Option<(*mut c_void, String)>,
    running: [Option<bool>; CHANNELS.len()],
    collect_running: bool,
}

unsafe extern "C" fn visit_node(value: *const c_void, _output: *mut c_void, context: *mut c_void) -> c_int {
    let node = unsafe { g_value_get_object(value) };
    let graph = unsafe { &mut *context.cast::<Graph>() };
    let Some(properties) = (unsafe { Properties::new(node) }) else { return 1 };
    if properties.is_fitted_array() {
        if graph.array.is_some() {
            return 0;
        }
        graph.array = Some((node, properties.get(c"object.serial").to_owned()));
    } else if graph.collect_running && properties.get(c"uke.microphone.internal") == "true" {
        if let Some(index) = channel_index(properties.get(c"uke.microphone.id")) {
            // Match the stock iterator's first published node for any existing manual path.
            graph.running[index].get_or_insert_with(|| unsafe { wp_node_get_state(node, null_mut()) } == NODE_RUNNING);
        }
    }
    1
}

unsafe fn graph_snapshot(manager: *mut c_void, collect_running: bool) -> Option<Graph> {
    if manager.is_null() {
        return None;
    }
    let iterator = NonNull::new(unsafe { wp_object_manager_new_iterator(manager) })?;
    let mut graph = Graph { array: None, running: [None; CHANNELS.len()], collect_running };
    let complete = unsafe { wp_iterator_fold(iterator.as_ptr(), visit_node, null_mut(), (&mut graph as *mut Graph).cast()) };
    unsafe { wp_iterator_unref(iterator.as_ptr()) };
    // More than one fitted array is ambiguous and suppresses manual routing.
    if complete == 0 {
        graph.array = None;
    }
    Some(graph)
}

unsafe extern "C" fn count_input_port(value: *const c_void, _output: *mut c_void, context: *mut c_void) -> c_int {
    let port = unsafe { g_value_get_object(value) };
    if !port.is_null() && unsafe { wp_port_get_direction(port) } == PORT_INPUT {
        let count = unsafe { &mut *context.cast::<u32>() };
        *count += 1;
        if *count > 2 {
            return 0;
        }
    }
    1
}

unsafe fn input_ports(node: *mut c_void) -> u32 {
    let Some(iterator) = NonNull::new(unsafe { wp_node_new_ports_iterator(node) }) else { return 0 };
    let mut count = 0_u32;
    unsafe {
        wp_iterator_fold(iterator.as_ptr(), count_input_port, null_mut(), (&mut count as *mut u32).cast());
        wp_iterator_unref(iterator.as_ptr());
    }
    count
}

struct Object(NonNull<c_void>);

impl Object {
    fn as_ptr(&self) -> *mut c_void { self.0.as_ptr() }
}

impl Drop for Object {
    fn drop(&mut self) {
        unsafe { g_object_unref(self.as_ptr()) }
    }
}

struct NodeWatch {
    node: Object,
    signal: c_ulong,
}

impl Drop for NodeWatch {
    fn drop(&mut self) {
        if self.signal != 0 {
            unsafe { g_signal_handler_disconnect(self.node.as_ptr(), self.signal) }
        }
    }
}

struct Observer {
    manager: Object,
    settings: Object,
    settings_id: usize,
    manager_signals: [c_ulong; 3],
    nodes: HashMap<NonNull<c_void>, NodeWatch>,
    selected: Option<usize>,
}

impl Drop for Observer {
    fn drop(&mut self) {
        self.nodes.clear();
        unsafe {
            wp_settings_unsubscribe(self.settings.as_ptr(), self.settings_id);
            for signal in self.manager_signals {
                if signal != 0 {
                    g_signal_handler_disconnect(self.manager.as_ptr(), signal);
                }
            }
        }
    }
}

unsafe fn connect(object: *mut c_void, signal: &CStr, callback: *const (), plugin: *mut c_void) -> c_ulong {
    let callback = unsafe { std::mem::transmute::<*const (), Callback>(callback) };
    unsafe { g_signal_connect_data(object, signal.as_ptr(), callback, plugin, null(), 0) }
}

fn selection(settings: &Object) -> Option<usize> {
    let json = NonNull::new(unsafe { wp_settings_get(settings.as_ptr(), SELECTION.as_ptr()) })?;
    let value = unsafe { wp_spa_json_parse_string(json.as_ptr()) };
    let index = channel_index(unsafe { text(value) });
    unsafe {
        g_free(value.cast());
        wp_spa_json_unref(json.as_ptr());
    }
    index
}

fn warn(message: &CStr) {
    const WARNING: c_uint = 1 << 4; // G_LOG_LEVEL_WARNING
    unsafe { g_log(c"uke-microphone".as_ptr(), WARNING, c"%s".as_ptr(), message.as_ptr()) }
}

fn reconcile(plugin: *mut c_void) {
    let Some(mut state) = (unsafe { plugin_state(plugin) }).and_then(|state| state.try_borrow_mut().ok()) else { return };
    let Some(observer) = state.observer.as_ref() else { return };
    if unsafe { wp_object_manager_is_installed(observer.manager.as_ptr()) } == 0 {
        return;
    }
    let selected = observer.selected.map_or("auto", |index| CHANNELS[index].0);
    if selected == "auto" && state.paths.0.iter().all(Option::is_none) {
        return;
    }
    let Some(graph) = (unsafe { graph_snapshot(observer.manager.as_ptr(), true) }) else { return };
    let serial = graph.array.as_ref().map_or("", |(_, serial)| serial.as_str());
    if !state.paths.reconcile(selected, graph.array.is_some(), serial, graph.running.map(|state| state == Some(true)),
        |id, channel, serial| Module::load(plugin, id, channel, serial))
    {
        warn(c"Manual microphone path unavailable; preserving raw capture");
    }
}

unsafe extern "C" fn changed(_settings: *mut c_void, _key: *const c_char, _value: *mut c_void, plugin: *mut c_void) {
    if let Some(mut state) = (unsafe { plugin_state(plugin) }).and_then(|state| state.try_borrow_mut().ok()) {
        if let Some(observer) = state.observer.as_mut() {
            observer.selected = selection(&observer.settings);
        }
    }
    reconcile(plugin);
}

unsafe extern "C" fn installed(_manager: *mut c_void, plugin: *mut c_void) {
    reconcile(plugin);
}

unsafe extern "C" fn node_state(_node: *mut c_void, _old: c_int, _new: c_int, plugin: *mut c_void) {
    reconcile(plugin);
}

unsafe extern "C" fn node_added(_manager: *mut c_void, node: *mut c_void, plugin: *mut c_void) {
    let Some(properties) = (unsafe { Properties::new(node) }) else { return };
    if properties.get(c"uke.microphone.internal") == "true"
        && channel_index(properties.get(c"uke.microphone.id")).is_some()
    {
        if let Some(mut state) = (unsafe { plugin_state(plugin) }).and_then(|state| state.try_borrow_mut().ok()) {
            if let (Some(observer), Some(node)) = (state.observer.as_mut(), NonNull::new(node)) {
                if let std::collections::hash_map::Entry::Vacant(entry) = observer.nodes.entry(node) {
                    if let Some(retained) = NonNull::new(unsafe { g_object_ref(node.as_ptr()) }) {
                        let signal = unsafe { connect(node.as_ptr(), c"state-changed", node_state as *const (), plugin) };
                        entry.insert(NodeWatch { node: Object(retained), signal });
                    }
                }
            }
        }
    }
    if properties.is_fitted_array() {
        reconcile(plugin);
    }
}

unsafe extern "C" fn node_removed(_manager: *mut c_void, node: *mut c_void, plugin: *mut c_void) {
    let watched = (unsafe { plugin_state(plugin) }).and_then(|state| state.try_borrow_mut().ok()).and_then(|mut state| {
        state.observer.as_mut().and_then(|observer| observer.nodes.remove(&NonNull::new(node)?))
    });
    drop(watched);
    if (unsafe { Properties::new(node) }).is_some_and(|properties| properties.is_fitted_array()) {
        reconcile(plugin);
    }
}

unsafe extern "C" fn target_action(
    plugin: *mut c_void, stream: *mut c_void, physical: *mut c_void, explicit: c_int, _data: *mut c_void,
) -> *mut c_char {
    if physical.is_null() || explicit != 0 {
        return null_mut();
    }
    let Some(state) = (unsafe { plugin_state(plugin) }).and_then(|state| state.try_borrow().ok()) else { return null_mut() };
    let Some((observer, selected)) = state.observer.as_ref().and_then(|o| o.selected.map(|s| (o, s))) else { return null_mut() };
    let Some(properties) = (unsafe { Properties::new(stream) }) else { return null_mut() };
    if !redirects(unsafe { input_ports(stream) }, properties.get(c"media.role"),
        properties.get(c"uke.microphone.internal") == "true",
        properties.get(c"uke.microphone.raw") == "true")
    {
        return null_mut();
    }
    let Some((array, serial)) = (unsafe { graph_snapshot(observer.manager.as_ptr(), false) })
        .and_then(|graph| graph.array) else { return null_mut() };
    if array == physical && state.paths.has_path(CHANNELS[selected].0, &serial) {
        return unsafe { g_strdup(TARGETS[selected].as_ptr()) };
    }
    null_mut()
}

unsafe extern "C" fn disable(plugin: *mut c_void) {
    if let Some(state) = unsafe { plugin_state(plugin) } {
        let previous = state.try_borrow_mut().ok().map(|mut state| std::mem::take(&mut *state));
        drop(previous); // Disconnect graph/settings before retiring owned paths.
    }
}

fn observe(plugin: *mut c_void) -> Option<()> {
    let core = Object(NonNull::new(unsafe { wp_object_get_core(plugin) })?);
    let settings = Object(NonNull::new(unsafe { wp_settings_find(core.as_ptr(), c"sm-settings".as_ptr()) })?);
    let manager = Object(NonNull::new(unsafe { wp_object_manager_new() })?);
    let pointer = manager.as_ptr();
    let node = unsafe { wp_node_get_type() };
    let state = unsafe { plugin_state(plugin) }?;
    let mut state = state.try_borrow_mut().ok()?;
    if state.observer.is_some() { return Some(()); }
    let interest = NonNull::new(unsafe { wp_object_interest_new_type(node) })?;
    unsafe {
        wp_object_manager_add_interest_full(pointer, interest.as_ptr());
        wp_object_manager_request_object_features(pointer, node, NODE_FEATURES);
    }
    let settings_id = unsafe { wp_settings_subscribe(settings.as_ptr(), SELECTION.as_ptr(), changed, plugin) };
    if settings_id == 0 { return None; }
    let manager_signals = unsafe { [
        connect(pointer, c"installed", installed as *const (), plugin),
        connect(pointer, c"object-added", node_added as *const (), plugin),
        connect(pointer, c"object-removed", node_removed as *const (), plugin),
    ] };
    state.observer = Some(Observer {
        selected: selection(&settings), manager, settings, settings_id, manager_signals, nodes: HashMap::new(),
    });
    drop(state);
    unsafe { wp_core_install_object_manager(core.as_ptr(), pointer) };
    Some(())
}

unsafe extern "C" fn enable(plugin: *mut c_void, _transition: *mut c_void) {
    if observe(plugin).is_none() {
        warn(c"Microphone graph observation unavailable; preserving raw capture");
    }
    unsafe { wp_object_update_features(plugin, ENABLED, 0) };
}

static ENABLE_OFFSET: OnceLock<usize> = OnceLock::new();
static MODULE_TYPE: OnceLock<Type> = OnceLock::new();

unsafe fn register_action(kind: Type, name: &CStr, handler: *const (), result: Type, params: &mut [Type]) {
    // GCallback erases the signature. The parameter and return GTypes give
    // GLib the exact signature of each C-ABI handler above.
    let erased: Callback = unsafe { std::mem::transmute(handler) };
    let closure = unsafe { g_cclosure_new(erased, null_mut(), null()) };
    unsafe {
        g_signal_newv(name.as_ptr(), kind, RUN_LAST_ACTION, closure, null(), null_mut(), null(),
                      result, params.len() as c_uint, params.as_mut_ptr());
    }
}

unsafe extern "C" fn class_init(class: *mut c_void, _data: *mut c_void) {
    let Some(&offset) = ENABLE_OFFSET.get() else { return };
    // WpPluginClass starts with WpObjectClass followed by enable and disable.
    // The registration code checks both class sizes and the slot alignment.
    unsafe { class.cast::<u8>().add(offset).cast::<Enable>().write(enable) };
    unsafe {
        class.cast::<u8>().add(offset + size_of::<Enable>())
            .cast::<unsafe extern "C" fn(*mut c_void)>().write(disable);
    };
    let kind = unsafe { g_type_from_name(c"UkeMicrophonePolicy".as_ptr()) };
    unsafe {
        let node = wp_node_get_type();
        register_action(kind, c"replacement-target", target_action as *const (), STRING, &mut [node, node, BOOL]);
    }
}

fn register_type() -> Type {
    let mut object = TypeQuery::default();
    let mut plugin = TypeQuery::default();
    let parent = unsafe { wp_plugin_get_type() };
    unsafe {
        g_type_query(wp_object_get_type(), &mut object);
        g_type_query(parent, &mut plugin);
    }
    let offset = object.class_size as usize;
    if offset == 0 || offset % align_of::<Enable>() != 0
        || plugin.class_size as usize != offset + 8 * size_of::<Enable>()
        || plugin.instance_size == 0
    {
        return 0;
    }
    let _ = ENABLE_OFFSET.set(offset);
    unsafe { g_type_register_static_simple(parent, c"UkeMicrophonePolicy".as_ptr(), plugin.class_size,
        class_init, plugin.instance_size, null(), 0) }
}

/// # Safety
/// WirePlumber passes its live WpCore and owns the returned GObject reference.
#[no_mangle]
pub unsafe extern "C" fn wireplumber__module_init(
    core: *mut c_void, _args: *mut c_void, _error: *mut *mut c_void,
) -> *mut c_void {
    let kind = *MODULE_TYPE.get_or_init(register_type);
    if kind == 0 || core.is_null() {
        return null_mut();
    }
    let plugin = unsafe { g_object_new(kind, c"name".as_ptr(), c"uke-microphone-policy".as_ptr(),
        c"core".as_ptr(), core, null::<c_char>()) };
    if !plugin.is_null() {
        let paths = Box::into_raw(Box::new(PluginState::default()));
        unsafe { g_object_set_qdata_full(plugin, state_key(), paths.cast(), drop_state) };
    }
    plugin
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    const IDLE: [bool; 4] = [false; 4];
    const RECORDING: [bool; 4] = [false, false, true, false];

    #[test]
    fn only_fitted_alsa_arrays_and_ordinary_capture_streams_are_eligible() {
        let fit = |tag, positions| fitted_array("Audio/Source", "alsa", "POCO-Pad-X1", "",
            tag, "4", positions);
        let tag = "mic:uke-4ch-v4 kernel:7.3.7-6";
        assert!(fit(tag, "[ AUX0 AUX1 AUX2 AUX3 ]"));
        assert!(fit(tag, r#"["AUX0","AUX1","AUX2","AUX3"]"#));
        for invalid in ["", "[ AUX1 AUX0 AUX2 AUX3 ]", "[ AUX0 AUX1 AUX2 ]",
                        "[ AUX0 AUX1 AUX2 AUX3 AUX4 ]", "[ AUX0 AUX1 AUX2 AUX3",
                        "{ a: AUX0, b: AUX1, c: AUX2, d: AUX3 }"] {
            assert!(!fit(tag, invalid));
        }
        assert!(!fit("mic:uke-4ch-v3 kernel:7.3.7-6", "[ AUX0 AUX1 AUX2 AUX3 ]"));
        assert!(redirects(1, "", false, false));
        assert!(redirects(2, "Communication", false, false));
        assert!(!redirects(4, "", false, false));
        assert!(!redirects(2, "Production", false, false));
        assert!(!redirects(2, "", true, false));
        assert!(!redirects(2, "", false, true));
    }

    struct RecordingPath<'a>(&'a Cell<usize>);

    impl Drop for RecordingPath<'_> {
        fn drop(&mut self) {
            self.0.set(self.0.get() + 1);
        }
    }

    #[test]
    fn keeps_running_path_across_selection_and_serial_changes() {
        fn no_load<'a>(_: &str, _: &str, _: &str) -> Option<RecordingPath<'a>> {
            panic!("no new loopback expected");
        }
        let dropped = Cell::new(0);
        let mut paths = Paths::default();
        assert!(paths.reconcile("auto", true, "81", IDLE, no_load));
        assert!(paths.reconcile("uke-amic4", true, "81", IDLE, |id, channel, serial| {
            assert_eq!((id, channel, serial), ("uke-amic4", "AUX2", "81"));
            Some(RecordingPath(&dropped))
        }));
        assert!(paths.has_path("uke-amic4", "81"));
        assert!(paths.reconcile("auto", true, "81", RECORDING, no_load));
        assert_eq!(dropped.get(), 0);
        assert!(paths.reconcile("uke-amic4", true, "82", RECORDING, no_load));
        assert!(!paths.has_path("uke-amic4", "82"));
        assert!(paths.reconcile("uke-amic4", true, "82", IDLE, |_, _, serial| {
            assert_eq!(serial, "82");
            assert_eq!(dropped.get(), 1); // The old idle path is removed before allocating.
            Some(RecordingPath(&dropped))
        }));
        assert!(paths.has_path("uke-amic4", "82"));
        assert!(paths.reconcile("auto", false, "", RECORDING, no_load));
        assert_eq!(dropped.get(), 2);
        assert!(!paths.has_path("uke-amic4", "82"));
    }

    #[test]
    fn refuses_bad_serial_and_failed_loopback() {
        let mut paths = Paths::<()>::default();
        assert!(paths.reconcile("uke-amic1", true, "81;bad", IDLE, |_, _, _| panic!("invalid serial")));
        assert!(!paths.reconcile("uke-amic1", true, "81", IDLE, |_, _, _| None));
        assert!(!paths.has_path("uke-amic1", "81"));
        let args = loopback("uke-amic1", "AUX0", "81");
        assert!(args.contains(r#""target.object": "81""#));
        assert!(args.contains(r#""node.passive": true"#));
        assert!(args.contains(r#""node.dont-reconnect": true"#));
        assert!(args.contains(r#""audio.position": ["AUX0"]"#));
    }
}
