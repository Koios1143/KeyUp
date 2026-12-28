; Extra steps of the installer. Everything is written for the current user; no administrator rights needed.
; The program is only added to the "Open with" list; the user's existing default player is not changed.

; The .kara song file is this program's own format; make it the default only when no other program uses it.

!include "${__FILEDIR__}\look.nsh"

!define KARA_PROGID "Karaoke.Media"
!define KARA_ARCHIVE "Karaoke.Archive"

; The first page explains what the installer does not contain and what is downloaded later. 1028 is Traditional Chinese, 2052 Simplified Chinese, 1033 English, 1041 Japanese.
LangString KaraWelcome 1028 "會安裝到目前的使用者，不需要系統管理員權限，也不會加入開機啟動。$\r$\n$\r$\n安裝檔只包含程式本身。之後使用時才從原作者的網站下載：$\r$\n$\r$\n• WebView2：現在，只在這台電腦沒有時$\r$\n• FFmpeg、yt-dlp、Deno：第一次匯入歌曲時$\r$\n• Python 環境：有 NVIDIA 顯示卡時，約 2.3 GB$\r$\n• 模型：在設定步驟選擇處理方式後，約 1.4 至 17 GB$\r$\n$\r$\n只使用簡易模式時不需要 Python 環境和模型。"
LangString KaraWelcome 1033 "Installs for the current user only. Administrator rights are not needed, and nothing is added to startup.$\r$\n$\r$\nThis installer contains only the app. The rest is downloaded from its original publishers when needed:$\r$\n$\r$\n• WebView2: now, only if this PC does not have it$\r$\n• FFmpeg, yt-dlp, Deno: on the first import$\r$\n• Python environment: with an NVIDIA graphics card, about 2.3 GB$\r$\n• Models: after you choose how songs are processed, about 1.4 to 17 GB$\r$\n$\r$\nSimple mode needs neither Python nor models."
LangString KaraWelcome 2052 "会安装到当前用户，不需要管理员权限，也不会加入开机启动。$\r$\n$\r$\n安装包只包含程序本身。之后使用时才从原作者的网站下载：$\r$\n$\r$\n• WebView2：现在，仅在这台电脑没有时$\r$\n• FFmpeg、yt-dlp、Deno：第一次导入歌曲时$\r$\n• Python 环境：有 NVIDIA 显卡时，约 2.3 GB$\r$\n• 模型：在设置步骤选择处理方式后，约 1.4 至 17 GB$\r$\n$\r$\n只使用简易模式时不需要 Python 环境和模型。"
LangString KaraWelcome 1041 "現在のユーザーにインストールします。管理者権限は不要で、スタートアップには登録しません。$\r$\n$\r$\nこのインストーラーに含まれるのはアプリ本体だけです。次のものは必要になったときに配布元からダウンロードします。$\r$\n$\r$\n• WebView2：このPCにない場合のみ、今すぐ$\r$\n• FFmpeg、yt-dlp、Deno：最初に曲を追加するとき$\r$\n• Python環境：NVIDIA GPUがある場合、約2.3 GB$\r$\n• モデル：初期設定で処理方法を選んだあと、約1.4～17 GB$\r$\n$\r$\nかんたんモードだけならPython環境もモデルも不要です。"
LangString KaraFileType 1028 "歌曲檔"
LangString KaraFileType 2052 "歌曲文件"
LangString KaraFileType 1033 "song"
LangString KaraFileType 1041 "曲ファイル"
!define MUI_WELCOMEPAGE_TEXT "$(KaraWelcome)"

!macro KARA_ADD_EXT EXT
  WriteRegStr HKCU "Software\Classes\.${EXT}\OpenWithProgids" "${KARA_PROGID}" ""
  WriteRegStr HKCU "Software\Classes\Applications\${MAINBINARYNAME}.exe\SupportedTypes" ".${EXT}" ""
!macroend
!macro KARA_DEL_EXT EXT
  DeleteRegValue HKCU "Software\Classes\.${EXT}\OpenWithProgids" "${KARA_PROGID}"
  DeleteRegKey /ifempty HKCU "Software\Classes\.${EXT}\OpenWithProgids"
  DeleteRegKey /ifempty HKCU "Software\Classes\.${EXT}"
!macroend

; Before updating or uninstalling, ask the running program to exit normally so that the database is saved completely.
; The program itself takes at most 12 seconds to clean up; wait 20 seconds here.
!macro KARA_QUIT_APP
  ${If} ${FileExists} "$INSTDIR\${MAINBINARYNAME}.exe"
    nsis_tauri_utils::FindProcessCurrentUser "${MAINBINARYNAME}.exe"
    Pop $R0
    ${If} $R0 = 0
      ExecWait '"$INSTDIR\${MAINBINARYNAME}.exe" --quit'
      StrCpy $R1 0
      ${Do}
        Sleep 500
        IntOp $R1 $R1 + 1
        nsis_tauri_utils::FindProcessCurrentUser "${MAINBINARYNAME}.exe"
        Pop $R0
        ${If} $R1 >= 40
          StrCpy $R0 1
        ${EndIf}
      ${LoopUntil} $R0 <> 0
    ${EndIf}
    !insertmacro KARA_WAIT_FREE "$INSTDIR\${MAINBINARYNAME}.exe"
  ${EndIf}
!macroend
; After the program exits, antivirus software may still be scanning the executable. Tauri checks only once next and stops at "permission denied" if it is in use, so first wait until nothing uses the file, at most 20 seconds.
!macro KARA_WAIT_FREE FILE
  StrCpy $R1 0
  ${Do}
    StrCpy $R3 0
    !insertmacro RestartManager_StartSession $R2
    ${If} $R2 != ""
      !insertmacro RestartManager_RegisterFile $R2 "${FILE}"
      ${If} $0 = 0
        System::Call 'RSTRTMGR::RmGetList(i $R2, *i .r1, *i 0, p 0, *i .r3) i .r0'
        ; 234 is ERROR_MORE_DATA: a program is using it.
        ${If} $0 = 234
          StrCpy $R3 1
        ${EndIf}
      ${EndIf}
      !insertmacro RestartManager_EndSession $R2
    ${EndIf}
    ${If} $R3 = 1
      IntOp $R1 $R1 + 1
      ${If} $R1 >= 40
        StrCpy $R3 0
      ${Else}
        Sleep 500
      ${EndIf}
    ${EndIf}
  ${LoopUntil} $R3 = 0
!macroend
!macro NSIS_HOOK_PREINSTALL
  !insertmacro KARA_QUIT_APP
!macroend
!macro NSIS_HOOK_PREUNINSTALL
  !insertmacro KARA_QUIT_APP
!macroend

!macro NSIS_HOOK_POSTINSTALL
  WriteRegStr HKCU "Software\Classes\${KARA_PROGID}" "" "${PRODUCTNAME}"
  WriteRegStr HKCU "Software\Classes\${KARA_PROGID}\DefaultIcon" "" '"$INSTDIR\${MAINBINARYNAME}.exe",0'
  WriteRegStr HKCU "Software\Classes\${KARA_PROGID}\shell\open\command" "" '"$INSTDIR\${MAINBINARYNAME}.exe" "%1"'
  WriteRegStr HKCU "Software\Classes\Applications\${MAINBINARYNAME}.exe" "FriendlyAppName" "${PRODUCTNAME}"
  WriteRegStr HKCU "Software\Classes\Applications\${MAINBINARYNAME}.exe\shell\open\command" "" '"$INSTDIR\${MAINBINARYNAME}.exe" "%1"'
  WriteRegStr HKCU "Software\Classes\${KARA_ARCHIVE}" "" "${PRODUCTNAME} $(KaraFileType)"
  WriteRegStr HKCU "Software\Classes\${KARA_ARCHIVE}\DefaultIcon" "" '"$INSTDIR\${MAINBINARYNAME}.exe",0'
  WriteRegStr HKCU "Software\Classes\${KARA_ARCHIVE}\shell\open\command" "" '"$INSTDIR\${MAINBINARYNAME}.exe" "%1"'
  WriteRegStr HKCU "Software\Classes\.kara\OpenWithProgids" "${KARA_ARCHIVE}" ""
  WriteRegStr HKCU "Software\Classes\Applications\${MAINBINARYNAME}.exe\SupportedTypes" ".kara" ""
  ReadRegStr $R0 HKCR ".kara" ""
  ${If} $R0 == ""
    WriteRegStr HKCU "Software\Classes\.kara" "" "${KARA_ARCHIVE}"
  ${EndIf}
  !insertmacro KARA_ADD_EXT "mp3"
  !insertmacro KARA_ADD_EXT "flac"
  !insertmacro KARA_ADD_EXT "wav"
  !insertmacro KARA_ADD_EXT "m4a"
  !insertmacro KARA_ADD_EXT "aac"
  !insertmacro KARA_ADD_EXT "ogg"
  !insertmacro KARA_ADD_EXT "opus"
  !insertmacro KARA_ADD_EXT "wma"
  !insertmacro KARA_ADD_EXT "aiff"
  !insertmacro KARA_ADD_EXT "aif"
  !insertmacro KARA_ADD_EXT "ape"
  !insertmacro KARA_ADD_EXT "alac"
  !insertmacro KARA_ADD_EXT "mp4"
  !insertmacro KARA_ADD_EXT "mkv"
  !insertmacro KARA_ADD_EXT "webm"
  !insertmacro KARA_ADD_EXT "mov"
  !insertmacro KARA_ADD_EXT "avi"
  !insertmacro KARA_ADD_EXT "m4v"
  !insertmacro KARA_ADD_EXT "ts"
  !insertmacro KARA_ADD_EXT "flv"
  !insertmacro KARA_ADD_EXT "mka"
  !insertmacro KARA_ADD_EXT "weba"
  System::Call 'shell32::SHChangeNotify(i 0x08000000, i 0, p 0, p 0)'
!macroend

!macro NSIS_HOOK_POSTUNINSTALL
  ${If} $UpdateMode <> 1
    ReadRegStr $R0 HKCU "Software\Classes\.kara" ""
    ${If} $R0 == "${KARA_ARCHIVE}"
      DeleteRegValue HKCU "Software\Classes\.kara" ""
    ${EndIf}
    DeleteRegValue HKCU "Software\Classes\.kara\OpenWithProgids" "${KARA_ARCHIVE}"
    DeleteRegKey /ifempty HKCU "Software\Classes\.kara\OpenWithProgids"
    DeleteRegKey /ifempty HKCU "Software\Classes\.kara"
    DeleteRegKey HKCU "Software\Classes\${KARA_ARCHIVE}"
    !insertmacro KARA_DEL_EXT "mp3"
    !insertmacro KARA_DEL_EXT "flac"
    !insertmacro KARA_DEL_EXT "wav"
    !insertmacro KARA_DEL_EXT "m4a"
    !insertmacro KARA_DEL_EXT "aac"
    !insertmacro KARA_DEL_EXT "ogg"
    !insertmacro KARA_DEL_EXT "opus"
    !insertmacro KARA_DEL_EXT "wma"
    !insertmacro KARA_DEL_EXT "aiff"
    !insertmacro KARA_DEL_EXT "aif"
    !insertmacro KARA_DEL_EXT "ape"
    !insertmacro KARA_DEL_EXT "alac"
    !insertmacro KARA_DEL_EXT "mp4"
    !insertmacro KARA_DEL_EXT "mkv"
    !insertmacro KARA_DEL_EXT "webm"
    !insertmacro KARA_DEL_EXT "mov"
    !insertmacro KARA_DEL_EXT "avi"
    !insertmacro KARA_DEL_EXT "m4v"
    !insertmacro KARA_DEL_EXT "ts"
    !insertmacro KARA_DEL_EXT "flv"
    !insertmacro KARA_DEL_EXT "mka"
    !insertmacro KARA_DEL_EXT "weba"
    DeleteRegKey HKCU "Software\Classes\Applications\${MAINBINARYNAME}.exe"
    DeleteRegKey HKCU "Software\Classes\${KARA_PROGID}"
    System::Call 'shell32::SHChangeNotify(i 0x08000000, i 0, p 0, p 0)'

    ; When "delete app data" is ticked, delete what can be downloaded again. Songs, accounts, scores and recordings are left for the user to decide.
    ${If} $DeleteAppDataCheckboxState = 1
      StrCpy $R0 "$LOCALAPPDATA\karaoke"
      RMDir /r "$R0\tools"
      RMDir /r "$R0\models"
      RMDir /r "$R0\worker-env"
      RMDir /r "$R0\worker-env-old"
      RMDir /r "$R0\worker"
      RMDir /r "$R0\python"
      RMDir /r "$R0\cache\uv"
      RMDir "$R0\cache"
      RMDir /r "$R0\webview"
      RMDir /r "$R0\logs"
      RMDir "$R0"
      ${If} ${FileExists} "$R0\*.*"
        ${If} $LANGUAGE = 1028
          MessageBox MB_OK|MB_ICONINFORMATION "已刪除下載的模型與工具。$\r$\n歌曲、帳號與成績保留在：$\r$\n$R0$\r$\n不需要時可以自行刪除這個資料夾。" /SD IDOK
        ${ElseIf} $LANGUAGE = 2052
          MessageBox MB_OK|MB_ICONINFORMATION "已删除下载的模型与工具。$\r$\n歌曲、账号与成绩保留在：$\r$\n$R0$\r$\n不需要时可以自行删除这个文件夹。" /SD IDOK
        ${ElseIf} $LANGUAGE = 1041
          MessageBox MB_OK|MB_ICONINFORMATION "ダウンロードしたモデルとツールを削除しました。$\r$\n曲、アカウント、成績は次の場所に残っています：$\r$\n$R0$\r$\n不要な場合は、このフォルダーを削除してください。" /SD IDOK
        ${Else}
          MessageBox MB_OK|MB_ICONINFORMATION "Downloaded models and tools were removed.$\r$\nSongs, accounts and scores were kept in:$\r$\n$R0$\r$\nDelete that folder yourself if you no longer need them." /SD IDOK
        ${EndIf}
      ${EndIf}
    ${EndIf}
  ${EndIf}
!macroend
