; Steps added to the Windows installer (tauri.windows.conf.json, nsis.installerHooks).
;
; The app was called Quire up to 0.9.0. The installer tells apps apart by name, so without this the
; renamed app would be installed beside the old one, and an in-app update (which makes no shortcuts)
; would leave the old icon opening the old version. After the new app is in place, the old one is
; removed with its own uninstaller. Run silently, that uninstaller keeps the meetings, settings and
; recordings: they belong to the app's identifier (com.openedtools.notes), which has not changed.

!define OLD_NAME "Quire"
!define OLD_UNINSTKEY "Software\Microsoft\Windows\CurrentVersion\Uninstall\${OLD_NAME}"
!define OLD_PRODUCTKEY "Software\${MANUFACTURER}\${OLD_NAME}"

!macro NSIS_HOOK_POSTINSTALL
  Push $R5
  Push $R6
  Push $R7
  ReadRegStr $R5 HKCU "${OLD_PRODUCTKEY}" ""
  ; The key names this app's maker. It stays until the old app is really gone, so a removal that
  ; failed is tried again by the next update.
  ${If} $R5 != ""
    ; Noted before the old uninstaller takes its shortcuts away
    StrCpy $R7 0
    ${If} ${FileExists} "$DESKTOP\${OLD_NAME}.lnk"
      StrCpy $R7 1
    ${EndIf}

    ${If} $R5 != $INSTDIR
    ${AndIf} ${FileExists} "$R5\${MAINBINARYNAME}.exe"
      DetailPrint "Removing ${OLD_NAME}, the app's earlier name"
      ${If} ${FileExists} "$R5\uninstall.exe"
        ; _?= makes it run in place, so this waits until it has finished
        ExecWait '"$R5\uninstall.exe" /S _?=$R5'
      ${EndIf}
      ; A virus scanner can hold the program for a moment after it is closed
      ${For} $R6 1 10
        ${IfThen} ${FileExists} "$R5\${MAINBINARYNAME}.exe" ${|} Delete "$R5\${MAINBINARYNAME}.exe" ${|}
        ${IfNot} ${FileExists} "$R5\${MAINBINARYNAME}.exe"
          ${ExitFor}
        ${EndIf}
        Sleep 500
      ${Next}
      ; Running in place, it cannot delete itself or its folder. Only an empty folder goes.
      ${IfNot} ${FileExists} "$R5\${MAINBINARYNAME}.exe"
        Delete "$R5\uninstall.exe"
        RMDir "$R5"
      ${EndIf}
    ${EndIf}

    ; Once the old app is gone (or this one was installed over it), nothing should still name it
    ${If} $R5 == $INSTDIR
    ${OrIfNot} ${FileExists} "$R5\${MAINBINARYNAME}.exe"
      Delete "$SMPROGRAMS\${OLD_NAME}.lnk"
      Delete "$DESKTOP\${OLD_NAME}.lnk"
      DeleteRegKey HKCU "${OLD_UNINSTKEY}"
      DeleteRegKey HKCU "${OLD_PRODUCTKEY}"
    ${EndIf}

    ; An in-app update makes no shortcuts, so the ones that were there are made under the new name
    ${IfNot} ${FileExists} "$SMPROGRAMS\${PRODUCTNAME}.lnk"
      CreateShortcut "$SMPROGRAMS\${PRODUCTNAME}.lnk" "$INSTDIR\${MAINBINARYNAME}.exe"
      !insertmacro SetLnkAppUserModelId "$SMPROGRAMS\${PRODUCTNAME}.lnk"
    ${EndIf}
    ${If} $R7 = 1
    ${AndIfNot} ${FileExists} "$DESKTOP\${PRODUCTNAME}.lnk"
      CreateShortcut "$DESKTOP\${PRODUCTNAME}.lnk" "$INSTDIR\${MAINBINARYNAME}.exe"
      !insertmacro SetLnkAppUserModelId "$DESKTOP\${PRODUCTNAME}.lnk"
    ${EndIf}
  ${EndIf}
  Pop $R7
  Pop $R6
  Pop $R5
!macroend
