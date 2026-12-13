// SPDX-License-Identifier: MIT
import org.kde.kwin as WM

WM.SceneEffect {
    id: scene
    visible: !!stageController && !!stageController.overviewScreen

    Stage { id: stageController }

    delegate: Overview {
        controller: stageController
        screen: WM.SceneView.screen
    }
}
