// SPDX-License-Identifier: MIT
import Gio from 'gi://Gio';
import GLib from 'gi://GLib';

export const uuid = 'uke-keyboard@senemos.org';
export const tr = GLib.get_language_names().some(l => /^tr(_|$)/.test(l));
export const t = (en, turkish) => tr ? turkish : en;
export const languages = {'system': t('System', 'Sistem'), tr: 'Türkçe Q', 'tr+f': 'Türkçe F', us: 'English', de: 'Deutsch', fr: 'Français', ru: 'Русский', es: 'Español', it: 'Italiano', ara: 'العربية'};
const path = GLib.build_filenamev([GLib.path_get_dirname(GLib.filename_from_uri(import.meta.url)[0]), 'schemas']);
export function preferences() {
    const source = Gio.SettingsSchemaSource.new_from_directory(path, Gio.SettingsSchemaSource.get_default(), false);
    return new Gio.Settings({settings_schema: source.lookup('org.senemos.Uke.Keyboard', false)});
}
let resources;
function data(name) {
    if (!resources) {
        const file = GLib.get_system_data_dirs().map(dir => dir + '/gnome-shell/gnome-shell-osk-layouts.gresource')
            .find(f => GLib.file_test(f, GLib.FileTest.IS_REGULAR));
        resources = Gio.Resource.load(file);
    }
    const bytes = resources.lookup_data('/org/gnome/shell/osk-layouts/' + name + '.json', 0);
    return JSON.parse(new TextDecoder().decode(bytes.get_data()));
}
let emojis;
export function emoji(page) {
    emojis ??= data('emoji').map(item => item.char);
    const start = (page % Math.ceil(emojis.length / 30)) * 30;
    return emojis.slice(start, start + 30);
}
const cache = new Map();
function levels(language) {
    if (!cache.has(language)) {
        try { cache.set(language, data(language).levels); }
        catch { cache.set(language, data('us').levels); }
    }
    return cache.get(language);
}
export function locale(language) {
    return ({us:'en_US',gb:'en_GB',tr:'tr_TR','tr+f':'tr_TR@f',de:'de_DE',fr:'fr_FR',ru:'ru_RU',es:'es_ES',it:'it_IT',ara:'ar'})[language] ?? language;
}
export const labels = {
    BackSpace: '⌫', Return: '↵', Shift: '⇧', Caps_Lock: '⇪', space: ' ',
    Left:'←',Right:'→',Up:'↑',Down:'↓', Prior:'PgUp', Next:'PgDn', Escape:'Esc',
    Control_L:'Ctrl', Alt_L:'Alt', Super_L:'Super', Alt_R:'AltGr', Delete:'Del',
    language:'◎', emoji:'☺', hide:'⌄', symbols:'?123', abc:'ABC', Tab:'⇥',
};
export const modifiers = new Set(['Control_L', 'Alt_L', 'Alt_R', 'Super_L', 'Shift']);
function characters(lang, upper, symbols, alternatives) {
    const layout = levels(lang.split('+')[0]);
    const level = layout[(symbols ? 2 : 0) + Number(upper)] ?? layout[0];
    const result = [];
    for (const row of level.rows) {
        const chars = [];
        for (const key of row) {
            if (!key.strings || !key.strings[0].trim()) continue;
            const [letter,...choices] = key.strings;
            chars.push(letter);
            if (choices.length) alternatives.set(letter,choices);
        }
        if (chars.length) result.push(chars);
    }
    if (!symbols && (lang === 'tr' || lang === 'tr+f')) {
        const rows = lang === 'tr' ? ['qwertyuıopğü','asdfghjklşi','zxcvbnmöç'] :
            ['fgğıodrnhpqw','uieaütkmlyşx','jövcçzsb'];
        const symbols = [..."@\\|=[]<>{}°€%#₺_&-+()/~*\"':;!?\\%"];
        const accents = {a:'âäáàåã',c:'çćč',e:'éèêë',g:'ğġ',i:'ıîíìï',ı:'iî',n:'ñń',o:'öôóòø',s:'şßśš',u:'üûúù',y:'ýÿ',z:'žź',ç:'cć',ğ:'g',ö:'oø',ş:'s',ü:'u'};
        Array.from('qwertyuıopğüasdfghjklşizxcvbnmöç').forEach((letter,i)=>{
            const key=upper ? letter.toLocaleUpperCase('tr') : letter;
            const extra=accents[letter]??'';
            alternatives.set(key,[...new Set([symbols[i],...(upper?extra.toLocaleUpperCase("tr"):extra),...(alternatives.get(key)??[])])]);
        });
        return rows.map(row => Array.from(upper ? row.toLocaleUpperCase('tr') : row));
    }
    return result;
}
export function layout(s, settings) {
    const get = key => settings.get_boolean(key);
    const rows = [];
    const alternatives = new Map();
    if (s.numeric && !s.desktop && !s.symbols)
        return {alternatives, rows: [['1','2','3','BackSpace'],['4','5','6','Tab'],['7','8','9','Return'],['symbols','0','.', 'hide']]};
    const chars = characters(s.lang, Boolean(s.shift !== s.caps), s.symbols, alternatives);
    const pc = s.desktop;
    const terminal = s.terminal || pc;
    if (pc && get('function-row'))
        rows.push(['Escape', ...Array.from({length:12},(_,i) => 'F'+(i+1)), 'Delete']);
    if (!s.symbols && (pc || get('numbers')))
        rows.push([...(pc ? ['`'] : []), ...Array.from(s.shift ? '!@#$%^&*()' : '1234567890'), ...(pc ? ['-','=','BackSpace'] : [])]);
    if (pc && s.symbols) chars[0].push('BackSpace');
    if (get('tab') || terminal) chars[0].unshift('Tab');
    if (pc) {
        chars[0].push('[',']',String.fromCharCode(92));
        chars[1].unshift('Caps_Lock');
        chars[1].push(';', "'",'Return');
    }
    const last = chars.at(-1);
    last.unshift('Shift');
    if (pc && !get('ansi')) last.splice(1,0,'<');
    last.push(...(pc ? [',','.','/','Shift'] : ['BackSpace']));
    rows.push(...chars);
    const bottom = [s.symbols ? 'abc' : 'symbols','language'];
    if (!s.private && !s.noEmoji) bottom.push('emoji');
    if (s.email) bottom.push('@');
    if (s.url) bottom.push('/');
    bottom.push(',', 'space','.', ...(pc ? [] : ['Return']), 'hide');
    rows.push(bottom);
    const mods = (pc ? get('pc-modifiers') : get('modifiers') || terminal) ? ['Control_L','Super_L','Alt_L','Alt_R'] : [];
    if (pc && get('function-row')) mods.push('Fn');
    const nav = (pc ? get('pc-navigation') : get('navigation') || terminal) ? ['Home','Prior','Next','End'] : [];
    if (get('arrows') || terminal) {
        bottom.splice(-1,0,'Up');
        nav.push('Left','Down','Right');
    }
    if (mods.length || nav.length) rows.push([...mods,...nav]);
    if (pc && get('numpad')) {
        const pad = [['7','8','9'],['4','5','6'],['1','2','3'],['0','.','Return']];
        pad.forEach((r,i) => rows[rows.length-4+i].push(...r));
    }
    return {rows, alternatives};
}
export function context(text, cursor, anchor) {
    if (text === null || cursor !== anchor || cursor < 0) return null;
    if (typeof text !== "string" || text.length > 65536) return null;
    const chars = Array.from(text);
    if (cursor > chars.length || /\p{L}/u.test(chars[cursor] ?? '')) return null;
    const before = chars.slice(Math.max(0,cursor-512),cursor).join('');
    const prefix = before.match(/\p{L}+$/u)?.[0] ?? '';
    if (Array.from(prefix).length > 32) return null;
    return {before,prefix,next:chars[cursor]};
}
export function replacement(ctx, word) {
    const count = Array.from(ctx.prefix).length;
    const leading = !count && /[.,?!;:]$/u.test(ctx.before) ? ' ' : '';
    const trailing = ctx.next === undefined || ctx.next === ' ' ? ' ' : '';
    return [-count, count + Number(ctx.next === ' '), leading + word + trailing];
}
export function privateField(purpose,hints,manual) {
    return manual || purpose === 8 || purpose === 12 || (hints & (64|128)) !== 0;
}
export function geometry(mode,monitor,settings) {
    const floating = mode === 'float' || mode === 'desktop';
    const w = Math.round(monitor.width * (floating ? settings.get_int('float-width')/100 : 1));
    const h = Math.round(monitor.height * (mode === 'static' ? 1 : settings.get_int(floating ? 'float-height' : 'dock-height')/100));
    return {w,h,x:monitor.x+Math.floor((monitor.width-w)/2), y:monitor.y+monitor.height-h};
}
