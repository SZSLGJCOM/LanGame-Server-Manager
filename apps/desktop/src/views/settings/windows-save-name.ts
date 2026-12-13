// Mirror app_core::is_windows_save_name at the editing boundary. A reserved
// device stem remains invalid with an extension, e.g. "NUL.sav".
export function isWindowsSaveName(name: string): boolean {
  if (!name || /[<>:"/\\|?*\x00-\x1f\x7f-\x9f]|[. ]$/.test(name)) return false;
  const stem = name.split(".", 1)[0].trimEnd();
  return !/^(?:con|prn|aux|nul|conin\$|conout\$|(?:com|lpt)[1-9¹²³])$/i.test(stem);
}
