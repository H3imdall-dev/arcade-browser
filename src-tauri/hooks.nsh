; Uninstalled (not updated): Windows is no longer told this is a browser (src/default.rs).
!macro NSIS_HOOK_PREUNINSTALL
  ${If} $UpdateMode <> 1
    DeleteRegValue HKCU "Software\RegisteredApplications" "Arcade Browser"
    DeleteRegKey HKCU "Software\Clients\StartMenuInternet\ArcadeBrowser"
    DeleteRegKey HKCU "Software\Classes\ArcadeBrowserURL"
  ${EndIf}
!macroend
