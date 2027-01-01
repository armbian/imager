// SPDX-License-Identifier: GPL-2.0-or-later
// Copyright (c) 2025-2027 Daniele Briguglio, superkali@armbian.com

import { useEffect } from 'react';
import { SCENE_WINDOW_CLASS } from '../config/sceneWindow';

/** Tells the styles that a large window is open: the toasts move under it */
export function useSceneWindowClass() {
  useEffect(() => {
    const { classList } = document.documentElement;
    classList.add(SCENE_WINDOW_CLASS);
    return () => classList.remove(SCENE_WINDOW_CLASS);
  }, []);
}
