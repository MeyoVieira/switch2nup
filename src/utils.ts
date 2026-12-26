export function formatBytes(bytes: number): string {
  if (bytes === 0) return "0 B";
  const units = ["B", "KB", "MB", "GB", "TB"];
  const k = 1024;
  const i = Math.min(Math.floor(Math.log(bytes) / Math.log(k)), units.length - 1);
  const val = bytes / Math.pow(k, i);
  return `${val >= 100 ? val.toFixed(0) : val >= 10 ? val.toFixed(1) : val.toFixed(2)} ${units[i]}`;
}

export function sanitizeFilename(name: string): string {
  return name
    .replace(/[<>:"/\\|?*\u0000-\u001F]/g, " ")
    .replace(/\s+/g, " ")
    .trim();
}

export function suggestOutputPath(
  baseFile: { path: string; file_name: string; title_name: string | null; title_id: string },
  outputDir: string | null,
): string {
  const dir =
    outputDir ||
    baseFile.path.replace(/[/\\][^/\\]+$/, "") ||
    ".";
  const stem = baseFile.title_name
    ? `${sanitizeFilename(baseFile.title_name)} [${baseFile.title_id.toUpperCase()}]`
    : baseFile.file_name.replace(/\.(nsp|xci)$/i, "");
  const sep = dir.endsWith("/") || dir.endsWith("\\") ? "" : "/";
  return `${dir}${sep}${stem}.nup`;
}

export function stageLabel(stage: string): string {
  switch (stage) {
    case "validating":
      return "Validando";
    case "extract_base":
      return "Extrayendo Base";
    case "decrypt_base":
      return "Descifrando Base";
    case "extract_update":
      return "Aplicando Update";
    case "extract_dlc":
      return "Extrayendo DLC";
    case "packing":
      return "Empaquetando .NUP";
    case "verifying":
      return "Verificando SHA-256";
    case "done":
      return "Completado";
    default:
      return "Procesando";
  }
}
