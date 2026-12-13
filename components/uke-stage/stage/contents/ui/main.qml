// SPDX-License-Identifier: MIT
import org.kde.kwin as WM

// The effect owns the controller. The strip uses small, input-masked windows
// so the underlying desktop remains interactive outside the previews.
WM.SceneEffect {
    Stage {}
}
