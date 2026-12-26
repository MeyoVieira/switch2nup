export type PackageKind = "base" | "update" | "addon" | "addon_update" | "system";

export type CompressionMode = "balanced" | "fast" | "raw";

export interface AppSettings {
  keys_path: string | null;
  output_dir: string | null;
  temp_dir: string | null;
  compression_mode: CompressionMode;
  verify_after_pack: boolean;
}

export interface AppBootstrapState {
  settings: AppSettings;
  keys_valid: boolean;
  nstool_available: boolean;
  nstool_version: string | null;
  nstool_error: string | null;
}

export interface InspectedSwitchFile {
  path: string;
  file_name: string;
  file_size: number;
  container_format: "NSP" | "XCI" | string;
  kind: PackageKind;
  title_id: string;
  base_title_id: string;
  version: number;
  version_display: string;
  title_name: string | null;
  publisher: string | null;
  display_version: string | null;
}

export interface ConversionRequest {
  keys_path: string;
  base_path: string;
  update_paths: string[];
  dlc_paths: string[];
  output_path: string;
  temp_dir: string | null;
  compression_mode: CompressionMode;
  verify_after_pack: boolean;
}

export interface ConversionProgressEvent {
  stage: string;
  message: string;
  percent: number;
  processed_files: number | null;
  total_files: number | null;
}

export interface PackStats {
  output_path: string;
  package_count: number;
  total_files: number;
  unique_extents: number;
  deduplicated_files: number;
  uncompressed_bytes: number;
  final_file_size: number;
}

export interface VerifiedPackageInfo {
  title_id: string;
  version: number;
  kind: PackageKind;
  has_exefs: boolean;
  has_romfs: boolean;
  standalone_update: boolean;
  meta_tlv_count: number;
}

export interface NupVerifyReport {
  file_size: number;
  uuid_hex: string;
  package_count: number;
  dir_count: number;
  file_count: number;
  uncompressed_bytes: number;
  stored_extent_bytes: number;
  zstd_files: number;
  raw_files: number;
  packages: VerifiedPackageInfo[];
}

export interface ConversionResult {
  stats: PackStats;
  verify_report: NupVerifyReport | null;
}
