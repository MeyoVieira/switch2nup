pub mod format;
pub mod meta;
pub mod packer;
pub mod verifier;

#[cfg(test)]
mod tests {
    use std::fs;
    use std::sync::atomic::AtomicBool;

    use tempfile::tempdir;

    use super::format::{PackageKind, DIR_SIZE, FILE_SIZE, HEADER_SIZE, PKG_SIZE};
    use super::meta::{extract_npdm_title_id, PackageMetadata};
    use super::packer::{pack_nup, PackOptions, PackageInput};
    use super::verifier::verify_nup;

    #[test]
    fn struct_sizes_match_spec() {
        assert_eq!(HEADER_SIZE, 0x80);
        assert_eq!(PKG_SIZE, 0x40);
        assert_eq!(DIR_SIZE, 0x18);
        assert_eq!(FILE_SIZE, 0x50);
    }

    #[test]
    fn pack_and_verify_base_update_dlc_with_dedup_and_zstd() {
        let tmp = tempdir().unwrap();

        // 1. Base package
        let base_dir = tmp.path().join("base");
        fs::create_dir_all(base_dir.join("exefs")).unwrap();
        fs::create_dir_all(base_dir.join("romfs/assets")).unwrap();
        // Compressible payload (lots of repeated bytes)
        let repeated = vec![0x42u8; 64 * 1024];
        fs::write(base_dir.join("romfs/assets/shared.bin"), &repeated).unwrap();
        fs::write(base_dir.join("romfs/assets/empty.dat"), b"").unwrap();
        fs::write(base_dir.join("romfs/.listing"), b"ignored artifact").unwrap();

        // Synthetic minimal valid NPDM (META + ACI0 with title_id 0x0100123456780000)
        let mut fake_npdm = vec![0u8; 0xA0];
        fake_npdm[0..4].copy_from_slice(b"META");
        fake_npdm[0x70..0x74].copy_from_slice(&0x80u32.to_le_bytes());
        fake_npdm[0x74..0x78].copy_from_slice(&0x20u32.to_le_bytes());
        fake_npdm[0x80..0x84].copy_from_slice(b"ACI0");
        fake_npdm[0x90..0x98].copy_from_slice(&0x0100_1234_5678_0000u64.to_le_bytes());
        fs::write(base_dir.join("exefs/main.npdm"), &fake_npdm).unwrap();
        assert_eq!(extract_npdm_title_id(&fake_npdm), Some(0x0100_1234_5678_0000));

        // 2. Update package (shares `shared.bin` to test cross-package dedup!)
        let upd_dir = tmp.path().join("update");
        fs::create_dir_all(upd_dir.join("exefs")).unwrap();
        fs::create_dir_all(upd_dir.join("romfs/assets")).unwrap();
        fs::write(upd_dir.join("exefs/main.npdm"), &fake_npdm).unwrap();
        fs::write(upd_dir.join("romfs/assets/shared.bin"), &repeated).unwrap();
        fs::write(upd_dir.join("romfs/assets/patch.txt"), b"v1.2.0 patch data").unwrap();

        // 3. DLC package
        let dlc_dir = tmp.path().join("dlc");
        fs::create_dir_all(dlc_dir.join("romfs")).unwrap();
        fs::write(dlc_dir.join("romfs/bonus_skin.bin"), b"dlc payload 12345").unwrap();

        let base_meta = PackageMetadata {
            title_name: Some("Test Adventure".into()),
            publisher: Some("Switch2NUP QA".into()),
            display_version: Some("1.2.0".into()),
            source_dump: Some("Switch2NUP-test".into()),
            ..Default::default()
        };

        let packages = vec![
            PackageInput {
                kind: PackageKind::Base,
                title_id: 0x0100_1234_5678_0000,
                version: 0,
                flags: 0,
                root_dir: base_dir,
                metadata: base_meta,
            },
            PackageInput {
                kind: PackageKind::Update,
                title_id: 0x0100_1234_5678_0800,
                version: 131_072, // 2.0.0
                flags: 0,
                root_dir: upd_dir,
                metadata: PackageMetadata::default(),
            },
            PackageInput {
                kind: PackageKind::Addon,
                title_id: 0x0100_1234_5678_1001,
                version: 0,
                flags: 0,
                root_dir: dlc_dir,
                metadata: PackageMetadata::default(),
            },
        ];

        let out_nup = tmp.path().join("merged.nup");
        let cancel = AtomicBool::new(false);
        let stats = pack_nup(
            &out_nup,
            packages,
            &PackOptions::default(),
            &cancel,
            |_| {},
        )
        .unwrap();

        assert_eq!(stats.package_count, 3);
        // .listing must have been excluded!
        // Base: main.npdm, shared.bin, empty.dat (3)
        // Update: main.npdm, shared.bin, patch.txt (3)
        // DLC: bonus_skin.bin (1) -> total 7 files
        assert_eq!(stats.total_files, 7);
        // Both main.npdm and shared.bin are duplicated across Base & Update
        assert_eq!(stats.deduplicated_files, 2);

        let report = verify_nup(&out_nup, true).unwrap();
        assert_eq!(report.package_count, 3);
        assert_eq!(report.file_count, 7);
        assert!(report.zstd_files >= 1, "expected compressible files to use zstd");
        assert!(report.packages[0].has_exefs);
        assert!(report.packages[0].has_romfs);
        assert!(!report.packages[1].standalone_update);
        assert!(!report.packages[2].has_exefs);
        assert!(report.packages[2].has_romfs);
    }

    #[test]
    fn standalone_update_sets_flag_bit0() {
        let tmp = tempdir().unwrap();
        let upd_dir = tmp.path().join("upd_only");
        fs::create_dir_all(upd_dir.join("romfs")).unwrap();
        fs::write(upd_dir.join("romfs/data.bin"), b"standalone update").unwrap();

        let out_nup = tmp.path().join("upd.nup");
        let cancel = AtomicBool::new(false);
        pack_nup(
            &out_nup,
            vec![PackageInput {
                kind: PackageKind::Update,
                title_id: 0x0100_0000_0001_0800,
                version: 65536,
                flags: 0,
                root_dir: upd_dir,
                metadata: PackageMetadata::default(),
            }],
            &PackOptions {
                use_zstd: false,
                zstd_level: 3,
                keep_listings: false,
            },
            &cancel,
            |_| {},
        )
        .unwrap();

        let report = verify_nup(&out_nup, true).unwrap();
        assert_eq!(report.package_count, 1);
        assert!(report.packages[0].standalone_update);
        assert_eq!(report.zstd_files, 0);
    }

    #[test]
    fn verify_rejects_corrupted_toc_and_extent() {
        let tmp = tempdir().unwrap();
        let base_dir = tmp.path().join("base");
        fs::create_dir_all(base_dir.join("romfs")).unwrap();
        fs::write(base_dir.join("romfs/payload.bin"), vec![0x5Au8; 8192]).unwrap();

        let out_nup = tmp.path().join("ok.nup");
        let cancel = AtomicBool::new(false);
        pack_nup(
            &out_nup,
            vec![PackageInput {
                kind: PackageKind::Base,
                title_id: 0x0100_0000_0002_0000,
                version: 0,
                flags: 0,
                root_dir: base_dir,
                metadata: PackageMetadata::default(),
            }],
            &PackOptions::default(),
            &cancel,
            |_| {},
        )
        .unwrap();

        let orig = fs::read(&out_nup).unwrap();

        // Corrupt 1 byte inside TOC (offset 0x90)
        let mut bad_toc = orig.clone();
        bad_toc[0x90] ^= 0xFF;
        let bad_toc_path = tmp.path().join("bad_toc.nup");
        fs::write(&bad_toc_path, &bad_toc).unwrap();
        assert!(verify_nup(&bad_toc_path, false).is_err());

        // Corrupt last byte inside blob/extent region
        let mut bad_blob = orig.clone();
        let last_idx = bad_blob.len() - 1;
        bad_blob[last_idx] ^= 0xFF;
        let bad_blob_path = tmp.path().join("bad_blob.nup");
        fs::write(&bad_blob_path, &bad_blob).unwrap();
        assert!(verify_nup(&bad_blob_path, true).is_err());
    }
}
