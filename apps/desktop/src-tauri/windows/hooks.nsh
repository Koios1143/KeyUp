; 安裝程式的附加步驟。全部寫在目前使用者底下，不需要系統管理員權限。
; 只把程式加進「開啟檔案」清單，不改變使用者原本的預設播放器。

; 歌曲檔 .kara 是這個程式自己的格式，沒有其他程式使用時才設為預設。

!define KARA_PROGID "Karaoke.Media"
!define KARA_ARCHIVE "Karaoke.Archive"

; 第一頁說明安裝程式不含什麼、之後會下載什麼。1028 為繁體中文，1033 為英文。
LangString KaraWelcome 1028 "會安裝到目前的使用者，不需要系統管理員權限，也不會加入開機啟動。$\r$\n$\r$\n安裝檔只包含程式本身。之後使用時才從原作者的網站下載：$\r$\n$\r$\n• WebView2：現在，只在這台電腦沒有時$\r$\n• FFmpeg、yt-dlp、Deno：第一次匯入歌曲時$\r$\n• Python 環境：選擇「標準」或「最佳」時，約 0.5 至 2.3 GB$\r$\n• 模型：在設定步驟選擇等級後，約 2 至 17 GB$\r$\n$\r$\n只使用簡易模式時不需要 Python 環境和模型。"
LangString KaraWelcome 1033 "Installs for the current user only. Administrator rights are not needed, and nothing is added to startup.$\r$\n$\r$\nThis installer contains only the app. The rest is downloaded from its original publishers when needed:$\r$\n$\r$\n• WebView2: now, only if this PC does not have it$\r$\n• FFmpeg, yt-dlp, Deno: on the first import$\r$\n• Python environment: for the Standard and Max tiers, about 0.5 to 2.3 GB$\r$\n• Models: after you choose a tier during setup, about 2 to 17 GB$\r$\n$\r$\nSimple mode needs neither Python nor models."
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

; 更新與解除安裝前，先請執行中的程式正常結束，資料庫才能完整存檔。
; 程式自己最多用 12 秒收尾，這裡等 20 秒。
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
  ${EndIf}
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
  WriteRegStr HKCU "Software\Classes\${KARA_ARCHIVE}" "" "${PRODUCTNAME} 歌曲檔"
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

    ; 勾選「刪除應用程式資料」時，刪掉可以重新下載的東西。歌曲、帳號、成績與錄音留給使用者決定。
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
        ${Else}
          MessageBox MB_OK|MB_ICONINFORMATION "Downloaded models and tools were removed.$\r$\nSongs, accounts and scores were kept in:$\r$\n$R0$\r$\nDelete that folder yourself if you no longer need them." /SD IDOK
        ${EndIf}
      ${EndIf}
    ${EndIf}
  ${EndIf}
!macroend
