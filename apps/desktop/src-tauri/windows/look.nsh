; 安裝與移除畫面的外觀：黑底、深色標題列與按鈕，和程式一致。
; 由 hooks.nsh 引入，時間點在 MUI2.nsh 之後、各頁面之前，所以可以在這裡改寫頁面巨集，不必維護整份 Tauri 範本。
; 側圖與頁首圖由 design/logo/installer.py 產生。

!include LogicLib.nsh
!include WinVer.nsh

!define KARA_BG "0B0B0D"
!define KARA_FIELD "1E1E22"
!define KARA_INK "FFFFFF"
!define KARA_INK2 "B8B8BD"

!define MUI_BGCOLOR "${KARA_BG}"
!define MUI_TEXTCOLOR "${KARA_INK}"
!define MUI_INSTFILESPAGE_COLORS "${KARA_INK2} ${KARA_BG}"
!define MUI_INSTFILESPAGE_PROGRESSBAR "colored smooth"
!define MUI_HEADERIMAGE_RIGHT
!define MUI_CUSTOMFUNCTION_GUIINIT KaraWindow
!define MUI_CUSTOMFUNCTION_UNGUIINIT un.KaraWindow

; 預設的中文字型是新細明體，換成 Windows 介面用的字型。
SetFont /LANG=1028 "Microsoft JhengHei UI" 9
SetFont /LANG=2052 "Microsoft YaHei UI" 9
SetFont /LANG=1033 "Segoe UI" 9
SetFont /LANG=1041 "Yu Gothic UI" 9

!macro KARA_LOOK UN
  ; $0 是一個按鈕：讓系統畫成深色版本。
  Function ${UN}KaraButton
    ; 按鈕圓角外的一圈由視窗決定顏色
    SetCtlColors $0 "${KARA_INK}" "${KARA_BG}"
    ${If} ${AtLeastBuild} 18362
      System::Call 'uxtheme::#133(p r0, i 1)'
      System::Call 'uxtheme::SetWindowTheme(p r0, w "DarkMode_Explorer", p 0)'
    ${EndIf}
  FunctionEnd

  Function ${UN}KaraWindow
    Push $0
    ${If} ${AtLeastBuild} 18362
      System::Call 'uxtheme::#135(i 2)'
      System::Call 'dwmapi::DwmSetWindowAttribute(p $HWNDPARENT, i 20, *i 1, i 4)'
    ${EndIf}
    SetCtlColors $HWNDPARENT "" "${KARA_BG}"
    GetDlgItem $0 $HWNDPARENT 1
    Call ${UN}KaraButton
    GetDlgItem $0 $HWNDPARENT 2
    Call ${UN}KaraButton
    GetDlgItem $0 $HWNDPARENT 3
    Call ${UN}KaraButton
    ; 分隔線與「Nullsoft Install System」。MUI 換頁時會再顯示它們，所以縮成沒有大小
    GetDlgItem $0 $HWNDPARENT 1035
    System::Call 'user32::MoveWindow(p r0, i 0, i 0, i 0, i 0, i 0)'
    GetDlgItem $0 $HWNDPARENT 1036
    System::Call 'user32::MoveWindow(p r0, i 0, i 0, i 0, i 0, i 0)'
    GetDlgItem $0 $HWNDPARENT 1045
    System::Call 'user32::MoveWindow(p r0, i 0, i 0, i 0, i 0, i 0)'
    GetDlgItem $0 $HWNDPARENT 1028
    System::Call 'user32::MoveWindow(p r0, i 0, i 0, i 0, i 0, i 0)'
    GetDlgItem $0 $HWNDPARENT 1256
    System::Call 'user32::MoveWindow(p r0, i 0, i 0, i 0, i 0, i 0)'
    GetDlgItem $0 $HWNDPARENT 1038
    SetCtlColors $0 "${KARA_INK2}" "${KARA_BG}"
    Pop $0
  FunctionEnd

  ; 目前這一頁的所有控制項。
  Function ${UN}KaraPage
    Push $0
    Push $1
    Push $2
    Push $3
    Push $4
    StrCpy $1 0
    ; 換頁的瞬間上一頁可能還在，所以每一個都處理
    ${Do}
    FindWindow $1 "#32770" "" $HWNDPARENT $1
    ${IfThen} $1 P= 0 ${|} ${ExitDo} ${|}
    SetCtlColors $1 "" "${KARA_BG}"
    System::Call 'user32::GetWindow(p r1, i 5) p .r0'
    ${DoWhile} $0 P<> 0
      System::Call 'user32::GetClassName(p r0, t .r2, i 64)'
      System::Call 'user32::GetWindowLong(p r0, i -16) i .r3'
      IntOp $3 $3 & 15
      ${If} $2 == "Button"
        ${If} $3 = 7
          ShowWindow $0 0
        ${ElseIf} $3 < 2
          Call ${UN}KaraButton
        ${Else}
          ; 有佈景主題的核取方塊不理會文字顏色
          System::Call 'uxtheme::SetWindowTheme(p r0, w " ", w " ")'
          SetCtlColors $0 "${KARA_INK}" "${KARA_BG}"
        ${EndIf}
      ${ElseIf} $2 == "Edit"
        System::Call 'uxtheme::SetWindowTheme(p r0, w "DarkMode_CFD", p 0)'
        SetCtlColors $0 "${KARA_INK}" "${KARA_FIELD}"
      ${ElseIf} $2 == "Static"
        SetCtlColors $0 "${KARA_INK}" "${KARA_BG}"
      ${ElseIf} $2 == "msctls_progress32"
        ; 不用佈景主題的綠色：去掉外框，改成白色細條
        System::Call 'uxtheme::SetWindowTheme(p r0, w " ", w " ")'
        System::Call 'user32::SetWindowLong(p r0, i -20, i 0)'
        System::Call 'user32::GetWindowLong(p r0, i -16) i .r3'
        IntOp $3 $3 & 0xFF7FFFFF
        System::Call 'user32::SetWindowLong(p r0, i -16, i r3)'
        SendMessage $0 0x409 0 0xFFFFFF
        SendMessage $0 0x2001 0 0x2E2A2A
        System::Call '*(i, i, i, i) p .r2'
        System::Call 'user32::GetWindowRect(p r0, p r2)'
        System::Call '*$2(i .r3, i, i .r4, i)'
        IntOp $3 $4 - $3
        System::Free $2
        System::Call 'user32::GetDpiForWindow(p r0) i .r4'
        IntOp $4 $4 / 16
        System::Call 'user32::SetWindowPos(p r0, p 0, i 0, i 0, i r3, i r4, i 0x36)'
      ${ElseIf} $2 == "SysListView32"
        Call ${UN}KaraButton
      ${EndIf}
      System::Call 'user32::GetWindow(p r0, i 2) p .r0'
    ${Loop}
    System::Call 'user32::RedrawWindow(p r1, p 0, p 0, i 0x185)'
    ${Loop}
    Pop $4
    Pop $3
    Pop $2
    Pop $1
    Pop $0
  FunctionEnd
!macroend
!insertmacro KARA_LOOK ""
!insertmacro KARA_LOOK "un."

; 選擇資料夾、安裝中、完成、確認移除、移除中：內容和 MUI 相同，只多了顯示時上色。
!macroundef MUI_PAGE_DIRECTORY
!macro MUI_PAGE_DIRECTORY
  !define MUI_PAGE_CUSTOMFUNCTION_SHOW KaraPage
  !insertmacro MUI_PAGE_INIT
  !insertmacro MUI_PAGEDECLARATION_DIRECTORY
!macroend
!macroundef MUI_PAGE_INSTFILES
!macro MUI_PAGE_INSTFILES
  !define MUI_PAGE_CUSTOMFUNCTION_SHOW KaraPage
  !insertmacro MUI_PAGE_INIT
  !insertmacro MUI_PAGEDECLARATION_INSTFILES
!macroend
!macroundef MUI_PAGE_FINISH
!macro MUI_PAGE_FINISH
  !define MUI_PAGE_CUSTOMFUNCTION_SHOW KaraPage
  !insertmacro MUI_PAGE_INIT
  !insertmacro MUI_PAGEDECLARATION_FINISH
!macroend
!macroundef MUI_UNPAGE_INSTFILES
!macro MUI_UNPAGE_INSTFILES
  !define MUI_PAGE_CUSTOMFUNCTION_SHOW un.KaraPage
  !insertmacro MUI_UNPAGE_INIT
  !insertmacro MUI_PAGEDECLARATION_INSTFILES
!macroend
; 範本在這一頁加了「刪除應用程式資料」，要等它加好再上色。
Function un.KaraConfirm
  Call un.ConfirmShow
  Call un.KaraPage
FunctionEnd
!macroundef MUI_UNPAGE_CONFIRM
!macro MUI_UNPAGE_CONFIRM
  !insertmacro MUI_UNSET MUI_PAGE_CUSTOMFUNCTION_SHOW
  !define MUI_PAGE_CUSTOMFUNCTION_SHOW un.KaraConfirm
  !insertmacro MUI_UNPAGE_INIT
  !insertmacro MUI_PAGEDECLARATION_CONFIRM
!macroend
; 「已經安裝過」是範本自己的頁面，它在顯示前最後一步是設定焦點。
!macro KARA_FOCUS HWND
  Call KaraPage
  SendMessage $HWNDPARENT ${WM_NEXTDLGCTL} ${HWND} 1
!macroend
!undef NSD_SetFocus
!define NSD_SetFocus "!insertmacro KARA_FOCUS "
