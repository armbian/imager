; SPDX-License-Identifier: GPL-2.0-or-later
; Copyright (c) 2025-2027 Daniele Briguglio, superkali@armbian.com

; Tauri leaves the folder of the removed app in the registry, and the .msi would install for everybody in that folder of one user.
!macro NSIS_HOOK_POSTUNINSTALL
  ${If} $UpdateMode <> 1
    DeleteRegValue SHCTX "${MANUPRODUCTKEY}" ""
    DeleteRegKey /ifempty SHCTX "${MANUPRODUCTKEY}"
    DeleteRegKey /ifempty SHCTX "${MANUKEY}"
  ${EndIf}
!macroend
