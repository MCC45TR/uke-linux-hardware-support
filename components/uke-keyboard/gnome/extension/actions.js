// SPDX-License-Identifier: MIT
import {t} from './model.js';

// The saved identifiers are locale-independent. Only these actions can be bound.
export const actions = {
    'volume-mute': [t('Mute', 'Sessiz'), 'AudioMute', 'audio-volume-muted-symbolic'],
    'volume-down': [t('Volume down', 'Sesi azalt'), 'AudioLowerVolume', 'audio-volume-low-symbolic'],
    'volume-up': [t('Volume up', 'Sesi artır'), 'AudioRaiseVolume', 'audio-volume-high-symbolic'],
    'mic-mute': [t('Mute microphone', 'Mikrofonu kapat'), 'AudioMicMute', 'microphone-sensitivity-muted-symbolic'],
    'brightness-down': [t('Brightness down', 'Parlaklığı azalt'), 'MonBrightnessDown', 'display-brightness-symbolic'],
    'brightness-up': [t('Brightness up', 'Parlaklığı artır'), 'MonBrightnessUp', 'display-brightness-symbolic'],
    previous: [t('Previous', 'Önceki'), 'AudioPrev', 'media-skip-backward-symbolic'],
    'play-pause': [t('Play or pause', 'Çal veya duraklat'), 'AudioPlay', 'media-playback-start-symbolic'],
    next: [t('Next', 'Sonraki'), 'AudioNext', 'media-skip-forward-symbolic'],
    stop: [t('Stop', 'Durdur'), 'AudioStop', 'media-playback-stop-symbolic'],
    capture: [t('Screenshot', 'Ekran görüntüsü'), 'Print', 'camera-photo-symbolic'],
    calculator: [t('Calculator', 'Hesap makinesi'), 'Calculator', 'accessories-calculator-symbolic'],
    copy: [t('Copy', 'Kopyala'), 'c', 'edit-copy-symbolic'],
    paste: [t('Paste', 'Yapıştır'), 'v', 'edit-paste-symbolic'],
    clipboard: [t('Clipboard', 'Pano'), null, 'edit-paste-symbolic'],
    hidden: [t('Hidden', 'Gizli')],
};
export const choices = Object.keys(actions);
export const defaults = [...choices.slice(0, 12), 'copy', 'paste', 'clipboard', 'volume-up', 'volume-mute', 'volume-down'];
export function assignments(saved) {
    return defaults.map((fallback, i) => {
        const index = choices.indexOf(saved[i]);
        return index < 0 || (i < 12 && index >= 12) ? fallback : saved[i];
    });
}
