; Chatterleaf's own steps in the Windows installer (tauri.windows.conf.json, nsis.installerHooks).
;
; Most people update from the earlier Chatterleaf, which has the same name, maker and folder, so
; the installer simply replaces it. Copies installed before the app was renamed (up to 0.9.0) are
; registered under the name "Quire" instead: the installer would put this app beside that one, and
; the old Start menu and desktop icons would keep opening it. So, after this app is in place:
;   1. a "Quire" copy in another folder is removed with its own uninstaller, run silently (that
;      keeps meetings, settings and recordings: they belong to com.openedtools.notes);
;   2. once it is gone, its icons and registry entries go too;
;   3. icons under the current name are made where the old ones were, since an update started
;      from inside the app makes none.
; If the old copy cannot be removed this time, its registry entry stays, so the next update
; tries again.

!define CL_RENAMED_FROM "Quire"
!define CL_RENAMED_PRODUCT_KEY "Software\${MANUFACTURER}\${CL_RENAMED_FROM}"
!define CL_RENAMED_UNINSTALL_KEY "Software\Microsoft\Windows\CurrentVersion\Uninstall\${CL_RENAMED_FROM}"

!macro NSIS_HOOK_POSTINSTALL
  Push $0 ; the old copy's folder
  Push $1 ; 1 when the old copy had a desktop icon
  Push $2 ; attempts

  ReadRegStr $0 HKCU "${CL_RENAMED_PRODUCT_KEY}" ""
  ${If} $0 != ""
    StrCpy $1 0
    ${IfThen} ${FileExists} "$DESKTOP\${CL_RENAMED_FROM}.lnk" ${|} StrCpy $1 1 ${|}

    ; 1. Remove the old copy when it lives in another folder
    ${If} $0 != $INSTDIR
      ${If} ${FileExists} "$0\${MAINBINARYNAME}.exe"
        DetailPrint "Removing the copy installed under the earlier name ${CL_RENAMED_FROM}"
        ${If} ${FileExists} "$0\uninstall.exe"
          ; _?= runs it from its own folder and waits for it to finish
          ExecWait '"$0\uninstall.exe" /S _?=$0'
        ${EndIf}
        ; A virus scanner may still hold the program for a moment
        StrCpy $2 0
        ${DoWhile} ${FileExists} "$0\${MAINBINARYNAME}.exe"
          Delete "$0\${MAINBINARYNAME}.exe"
          IntOp $2 $2 + 1
          ${IfThen} $2 >= 10 ${|} ${ExitDo} ${|}
          Sleep 500
        ${Loop}
        ${IfNot} ${FileExists} "$0\${MAINBINARYNAME}.exe"
          ; The uninstaller, run in place, cannot delete itself; an empty folder goes with it
          Delete "$0\uninstall.exe"
          RMDir "$0"
        ${EndIf}
      ${EndIf}
    ${EndIf}

    ; 2. Gone (or replaced in this same folder): nothing should name it any more
    ${If} $0 == $INSTDIR
    ${OrIfNot} ${FileExists} "$0\${MAINBINARYNAME}.exe"
      Delete "$SMPROGRAMS\${CL_RENAMED_FROM}.lnk"
      Delete "$DESKTOP\${CL_RENAMED_FROM}.lnk"
      DeleteRegKey HKCU "${CL_RENAMED_UNINSTALL_KEY}"
      DeleteRegKey HKCU "${CL_RENAMED_PRODUCT_KEY}"
    ${EndIf}

    ; 3. Icons under the current name
    ${IfNot} ${FileExists} "$SMPROGRAMS\${PRODUCTNAME}.lnk"
      CreateShortcut "$SMPROGRAMS\${PRODUCTNAME}.lnk" "$INSTDIR\${MAINBINARYNAME}.exe"
      !insertmacro SetLnkAppUserModelId "$SMPROGRAMS\${PRODUCTNAME}.lnk"
    ${EndIf}
    ${If} $1 = 1
      ${IfNot} ${FileExists} "$DESKTOP\${PRODUCTNAME}.lnk"
        CreateShortcut "$DESKTOP\${PRODUCTNAME}.lnk" "$INSTDIR\${MAINBINARYNAME}.exe"
        !insertmacro SetLnkAppUserModelId "$DESKTOP\${PRODUCTNAME}.lnk"
      ${EndIf}
    ${EndIf}
  ${EndIf}

  Pop $2
  Pop $1
  Pop $0
!macroend

; Uninstalled for good (not to be replaced by an update), the daily audio check in Task Scheduler
; goes too: it would start a program that is gone. The program knows the task's name
; (src/retention/task.rs), so it is asked to, before its file is deleted.
!macro NSIS_HOOK_PREUNINSTALL
  ${If} $UpdateMode <> 1
  ${AndIf} ${FileExists} "$INSTDIR\${MAINBINARYNAME}.exe"
    ExecWait '"$INSTDIR\${MAINBINARYNAME}.exe" --remove-daily-check'
  ${EndIf}
!macroend
