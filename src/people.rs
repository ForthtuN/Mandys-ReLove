//! The partners added in version 8, after Mandy and Vicki. All of it read 2026-12-16 from the game's
//! own files (1.0.2.1): `own` from each one's character kit, every piece their outfits use that is in
//! no slot of clothing (the same reading gives Mandy's and Vicki's lists of `roster.rs` whole); the
//! texts and the pictures from the phone's contacts and the 13 languages.

use crate::style::Part;

pub struct Person {
    #[cfg_attr(not(test), allow(dead_code))]
    pub id: &'static str,
    pub name: &'static str,
    pub key: u64,
    /// Body, skin, brows, hair and make-up of their looks.
    pub own: &'static [u32],
    /// Those of them that Lucia's own outfits hold too: never a sign of this person.
    pub shared: &'static [u32],
    /// Their hair, brows and make-up that the tables of `style.rs` do not have.
    pub style: &'static [(u32, Part)],
    /// Their name where it is not written as `name`, for each of `LUCIA_ELSEWHERE`. The game's own
    /// text of it is there only while one of their missions is.
    pub elsewhere: [&'static str; 5],
    /// Their contact's picture, and their other one (0: none).
    pub picture: u64,
    pub other_picture: u64,
    /// Their short names, and the texts where it is theirs for certain.
    pub shorts: &'static [&'static str],
    pub by_short: &'static [u32],
    /// The texts that name them and not Lucia, Mandy or Vicki.
    pub named: &'static [u32],
}

/// Lucia's name in Russian, Japanese, Korean and Chinese (Traditional, Simplified); in the game's other
/// languages it, and everyone's here, is in Latin letters.
pub const LUCIA_ELSEWHERE: [&str; 5] = ["Лусия", "ルシア", "루시아", "露西亞", "露西娅"];

#[rustfmt::skip]
pub const ALL: [Person; 8] = [
    Person {
        id: "valentina",
        name: "Valentina",
        key: 0x93c2_cf38_3849_8dd7,
        own: &[
            0x09b3_8f1f, 0x1283_a1ae, 0x1a39_85c4, 0x2593_1df4, 0x2722_8947, 0x2d33_8191, 0x32e6_191c, 0x391f_c25f, 0x3abd_dada, 0x3c8f_c909,
            0x444f_d895, 0x51d3_c597, 0x53f9_a174, 0x58be_41ae, 0x6996_7828, 0x6c37_6ed0, 0x72c8_3830, 0x806b_7d17, 0x8989_f992, 0x8ee4_1e40,
            0x917f_47d3, 0x9618_8b26, 0x997b_ea68, 0x999e_33c4, 0x9a20_772d, 0xadb2_06b7, 0xc2e4_d73b, 0xc556_0645, 0xcc0b_a891, 0xcd4e_c2e1,
            0xd86b_d72a, 0xe2cf_81e3, 0xe619_434a, 0xe800_877c, 0xed6a_773c, 0xf450_1057, 0xf688_e384,
        ],
        shared: &[
            0x09b3_8f1f, 0x6c37_6ed0, 0x72c8_3830, 0x9a20_772d, 0xadb2_06b7, 0xc2e4_d73b, 0xcd4e_c2e1, 0xf688_e384,
        ],
        style: &[
            (0x1a39_85c4, Part::HairColor), (0x2722_8947, Part::Hair), (0x32e6_191c, Part::Brows), (0x391f_c25f, Part::HairColor), (0x3c8f_c909, Part::Blush),
            (0x444f_d895, Part::Blush), (0x51d3_c597, Part::HairColor), (0x999e_33c4, Part::Hair), (0xed6a_773c, Part::Lipstick), (0xf450_1057, Part::Lipstick),
        ],
        elsewhere: ["Валентина", "ヴァレンティーナ", "발렌티나", "瓦倫蒂娜", "瓦伦蒂娜"],
        picture: 0x1c7d_2668_4897_074c,
        other_picture: 0xd422_c403_65aa_01d4,
        shorts: &["Vale"],
        by_short: &[0x8f1d_e1d5, 0xab83_25f2, 0xe225_9336],
        named: &[
            0x086b_ef55, 0x091b_be5c, 0x0c2a_fb27, 0x236f_6c1b, 0x2aa5_912f, 0x33a9_853c, 0x3fae_710c, 0x481e_1ac3, 0x4ae2_e823, 0x516f_e178,
            0x53b2_cee7, 0x5efe_3230, 0x6046_b90f, 0x61a3_c192, 0x6622_9618, 0x67f0_f712, 0x6953_ec83, 0x83f3_d290, 0x8c12_68e0, 0x8e75_e84a,
            0x8f1d_e1d5, 0x92d9_4fbe, 0xab83_25f2, 0xb29a_33cb, 0xc712_9153, 0xcab1_5bfc, 0xd620_5af4, 0xe225_9336, 0xefa7_0b10, 0xf368_edd8,
            0xf384_c6a5, 0xf752_2ad3, 0xfe81_34d6,
        ],
    },
    Person {
        id: "andrea",
        name: "Andrea",
        key: 0xe964_8a99_e287_0f62,
        own: &[
            0x038a_a37c, 0x062c_9306, 0x06be_d6f8, 0x083a_37e5, 0x0f1e_feb5, 0x13d3_d1c8, 0x17cc_dd4f, 0x1f91_8c93, 0x204b_bb69, 0x263a_01db,
            0x2746_07d2, 0x2b53_f96d, 0x3331_fb97, 0x3497_8b80, 0x37de_f9b8, 0x3c8f_c909, 0x3e3c_bbde, 0x4109_6158, 0x4a1c_4664, 0x4a23_093d,
            0x521e_d5d2, 0x56c8_6deb, 0x58ed_26d1, 0x6675_a3a8, 0x72c8_3830, 0x759d_a82d, 0x776b_20b8, 0x7b8d_470f, 0x7bbf_ec76, 0x8123_3244,
            0x829b_0256, 0x8e89_e281, 0x95a2_db42, 0x9a20_772d, 0x9ab7_ebb0, 0x9c80_f3da, 0xa0e6_0af2, 0xa25c_07d9, 0xa2a8_f72c, 0xadb2_06b7,
            0xae1a_ac2d, 0xb0b0_c1e7, 0xb33a_db6b, 0xb854_c3ad, 0xbb8c_2008, 0xbfd7_d489, 0xc209_6498, 0xc613_4de3, 0xd1dd_d802, 0xd51f_a5d8,
            0xda1b_714f, 0xda9a_45cf, 0xdc8c_5595, 0xe7f7_52cb, 0xec07_21bf, 0xed03_0e9a, 0xedec_524e, 0xf113_08d5, 0xfcc0_71c8, 0xff1e_eb7f,
        ],
        shared: &[
            0x06be_d6f8, 0x17cc_dd4f, 0x2b53_f96d, 0x3497_8b80, 0x4109_6158, 0x6675_a3a8, 0x72c8_3830, 0x776b_20b8, 0x9a20_772d, 0x9c80_f3da,
            0xa0e6_0af2, 0xa2a8_f72c, 0xadb2_06b7, 0xb0b0_c1e7, 0xc209_6498, 0xdc8c_5595, 0xed03_0e9a, 0xedec_524e, 0xf113_08d5, 0xfcc0_71c8,
        ],
        style: &[
            (0x062c_9306, Part::Hair), (0x2746_07d2, Part::Hair), (0x3331_fb97, Part::Hair), (0x37de_f9b8, Part::HairColor), (0x3c8f_c909, Part::Blush),
            (0x4a1c_4664, Part::Lipstick), (0x4a23_093d, Part::Eyeshadow), (0x521e_d5d2, Part::Makeup), (0x759d_a82d, Part::Hair), (0x7bbf_ec76, Part::Eyeshadow),
            (0xae1a_ac2d, Part::Blush), (0xb33a_db6b, Part::Eyeshadow), (0xb854_c3ad, Part::Blush), (0xbb8c_2008, Part::Lipstick), (0xbfd7_d489, Part::Hair),
            (0xe7f7_52cb, Part::Hair), (0xec07_21bf, Part::Hair),
        ],
        elsewhere: ["Андреа", "アンドレア", "안드레아", "安德莉亞", "安德莉娅"],
        picture: 0x5d30_5bd8_8a53_b2de,
        other_picture: 0,
        shorts: &[],
        by_short: &[],
        named: &[
            0x0aee_ee9e, 0x1503_3c11, 0x1c83_aa21, 0x218f_3ab5, 0x21fc_3640, 0x22cf_8854, 0x23d6_e59f, 0x2542_b26b, 0x357d_eca7, 0x3aea_4e98,
            0x3c53_5208, 0x42a9_b89a, 0x573d_799d, 0x597e_4c19, 0x5edd_298a, 0x6524_6dd2, 0x6605_fd86, 0x6c41_9d0c, 0x706e_3f89, 0x7166_2f0a,
            0x78b3_dd65, 0x79d0_e6dd, 0x8a5e_7702, 0x9ccc_4342, 0xaa97_432c, 0xadba_83f2, 0xb588_cabb, 0xbb61_dd62, 0xbbc6_920e, 0xbc00_497e,
            0xbdf5_4bbb, 0xc6ef_f799, 0xd71b_eb84, 0xe53a_6155, 0xe5d3_d762, 0xf78c_fa23, 0xfba3_0fb1,
        ],
    },
    Person {
        id: "nicole",
        name: "Nicole",
        key: 0x2d01_873c_887f_0976,
        own: &[
            0x01f8_3d44, 0x0246_007a, 0x0513_85b5, 0x0586_7ad9, 0x07d9_86dd, 0x09ab_6f99, 0x0edd_ee95, 0x1045_854b, 0x10a2_5d66, 0x2a7b_538b,
            0x2d02_589d, 0x3638_97d8, 0x3845_e72b, 0x3966_7161, 0x3c8f_c909, 0x4109_6158, 0x4a59_7a36, 0x4a8d_f156, 0x500e_1de7, 0x535c_3858,
            0x55bc_168d, 0x622d_e3b0, 0x6655_f280, 0x7283_cce7, 0x72c8_3830, 0x776b_20b8, 0x814a_c328, 0x862b_6327, 0x86ab_4071, 0x9187_134f,
            0x9a20_772d, 0xa2a8_f72c, 0xaab7_7ede, 0xab69_479f, 0xab91_7c53, 0xadb2_06b7, 0xb03c_9257, 0xb0b0_c1e7, 0xc043_efd4, 0xc16b_785b,
            0xed03_0e9a, 0xf6ed_0aab, 0xfcc0_71c8,
        ],
        shared: &[
            0x2a7b_538b, 0x2d02_589d, 0x3966_7161, 0x4109_6158, 0x72c8_3830, 0x776b_20b8, 0x9a20_772d, 0xa2a8_f72c, 0xadb2_06b7, 0xb03c_9257,
            0xb0b0_c1e7, 0xed03_0e9a, 0xfcc0_71c8,
        ],
        style: &[
            (0x0586_7ad9, Part::Hair), (0x09ab_6f99, Part::Hair), (0x3638_97d8, Part::Lashes), (0x3c8f_c909, Part::Blush), (0xab69_479f, Part::HairColor),
        ],
        elsewhere: ["Николь", "ニコール", "니콜", "妮可", "妮可"],
        picture: 0xb6f5_7f01_60fd_16fc,
        other_picture: 0,
        shorts: &[],
        by_short: &[],
        named: &[
            0x0694_5021, 0x3b2a_bad6, 0x4172_24ad, 0x54e5_a4a6, 0x56ce_a8d4, 0x5a41_b0c9, 0x64ba_72ba, 0x6e71_a35c, 0x7278_0ed7, 0x786f_f186,
            0x7b19_fdc9, 0x7da1_47df, 0x8c5d_fedd, 0x9527_eb45, 0x96d8_3f90, 0xa3de_1e06, 0xa5a7_9431, 0xa738_36e4, 0xab2a_e0f9, 0xbf87_8fae,
            0xc29e_43f2, 0xc5b8_0afa, 0xc83c_f0fd, 0xc8ab_4205, 0xc90f_373e, 0xdf90_eec4, 0xe3f9_e415, 0xe560_a2fa, 0xe82f_b8e8, 0xf0a8_2d0b,
            0xf2c9_2f30, 0xf49e_87fd, 0xfe93_037c,
        ],
    },
    Person {
        id: "petra",
        name: "Petra",
        key: 0x0684_90b0_dff2_cd9c,
        own: &[
            0x01f8_3d44, 0x0246_007a, 0x1045_854b, 0x20ea_ffa6, 0x2d33_8191, 0x3845_e72b, 0x401a_a6e3, 0x4432_5839, 0x4a8d_f156, 0x4f1d_7143,
            0x535c_3858, 0x55bc_168d, 0x5a83_7217, 0x6450_ef5d, 0x64f4_9cf5, 0x66ce_a497, 0x6996_7828, 0x70da_e552, 0x72c8_3830, 0x806b_7d17,
            0x85d1_6053, 0x89b0_ac16, 0x8ee4_1e40, 0x9187_134f, 0x9a20_772d, 0xadb2_06b7, 0xb54e_447f, 0xbe68_ac34, 0xc06f_6634, 0xc16b_785b,
            0xc43f_7e49, 0xc8be_9e9e, 0xcdb1_358e, 0xe204_002a, 0xf1b2_8a0a, 0xf9bf_c9be,
        ],
        shared: &[
            0x20ea_ffa6, 0x70da_e552, 0x72c8_3830, 0x9a20_772d, 0xadb2_06b7,
        ],
        style: &[
            (0x401a_a6e3, Part::Lipstick), (0x5a83_7217, Part::Hair), (0x6450_ef5d, Part::HairColor), (0xc43f_7e49, Part::Hair), (0xcdb1_358e, Part::Hair),
            (0xf1b2_8a0a, Part::HairColor),
        ],
        elsewhere: ["Петра", "ペトラ", "페트라", "佩特拉", "佩特拉"],
        picture: 0x7e4b_e3d6_b27f_0811,
        other_picture: 0,
        shorts: &[],
        by_short: &[],
        named: &[
            0x0411_d884, 0x0c50_aac6, 0x2acc_9caa, 0x2eb4_4ba4, 0x39e2_1824, 0x3c09_4979, 0x4d6a_c288, 0x5773_08d9, 0xae4b_8b73, 0xdf90_8ba3,
        ],
    },
    Person {
        id: "kat",
        name: "Kat",
        key: 0xc109_b0fc_fa93_4ae2,
        own: &[
            0x09ab_6f99, 0x0e22_12c3, 0x1340_1b8b, 0x14e0_819e, 0x2186_36e4, 0x2596_46e4, 0x291d_a2db, 0x2a7b_538b, 0x2d33_8191, 0x3360_e279,
            0x391f_c25f, 0x3ddb_70c1, 0x418c_4d84, 0x46b9_4881, 0x4a5a_491c, 0x4bca_f177, 0x5d78_8b10, 0x5f4b_2c62, 0x621a_2f60, 0x662b_740c,
            0x72c8_3830, 0x776b_20b8, 0x806b_7d17, 0x8123_3244, 0x8731_a5d4, 0x8a95_575d, 0x9a20_772d, 0x9edd_da1c, 0x9fe0_e615, 0xa039_49f3,
            0xa0e6_0af2, 0xa2a8_f72c, 0xaae1_d9d4, 0xadb2_06b7, 0xb504_8ff6, 0xb936_350f, 0xbc5f_57d2, 0xc1fe_4f6c, 0xc556_0645, 0xc7c5_5c52,
            0xc8be_9e9e, 0xc91c_e06d, 0xcdb6_9665, 0xcea9_6fc5, 0xd48f_fc23, 0xd51f_a5d8, 0xd86b_d72a, 0xdc8c_5595, 0xdf88_918f, 0xe064_abca,
            0xe1a7_25e3, 0xe63e_f435, 0xe8c2_f32a, 0xea89_cb77, 0xed03_0e9a, 0xf450_1057, 0xf6d0_a7fd, 0xf8ae_6668, 0xf8be_3faf, 0xfae6_6aec,
            0xffc3_d28a,
        ],
        shared: &[
            0x291d_a2db, 0x2a7b_538b, 0x4a5a_491c, 0x72c8_3830, 0x776b_20b8, 0x9a20_772d, 0xa0e6_0af2, 0xa2a8_f72c, 0xadb2_06b7, 0xd48f_fc23,
            0xdc8c_5595, 0xed03_0e9a, 0xffc3_d28a,
        ],
        style: &[
            (0x09ab_6f99, Part::Hair), (0x0e22_12c3, Part::Lipstick), (0x1340_1b8b, Part::Lipstick), (0x2186_36e4, Part::Eyeshadow), (0x2596_46e4, Part::Eyeshadow),
            (0x3360_e279, Part::Eyeshadow), (0x391f_c25f, Part::HairColor), (0x3ddb_70c1, Part::Lipstick), (0x5f4b_2c62, Part::Hair), (0x662b_740c, Part::Lipstick),
            (0x9edd_da1c, Part::Lipstick), (0xcea9_6fc5, Part::Eyeshadow), (0xdf88_918f, Part::Eyeshadow), (0xe064_abca, Part::HairColor), (0xe63e_f435, Part::Lipstick),
            (0xe8c2_f32a, Part::Hair), (0xea89_cb77, Part::Lipstick), (0xf450_1057, Part::Lipstick), (0xf8ae_6668, Part::Lipstick), (0xfae6_6aec, Part::Lipstick),
        ],
        elsewhere: ["Кэт", "カット", "캣", "凱特", "卡特"],
        picture: 0x9824_e281_64ed_4cbd,
        other_picture: 0xd43a_ef94_c5b0_d775,
        shorts: &[],
        by_short: &[],
        named: &[
            0x25fa_e865, 0x27b9_5ce8, 0x39fb_6052, 0x521a_f464, 0x57c4_1be3, 0x7fc2_305c, 0x9530_24d5, 0x97b7_e082, 0xa366_8f57, 0xabec_8a72,
            0xb026_0a55, 0xc2cc_cfaf, 0xd1e0_42fe, 0xe19e_0c51, 0xe277_5e48,
        ],
    },
    Person {
        id: "roxy",
        name: "Roxy",
        key: 0x607d_06da_3e30_8a2c,
        own: &[
            0x00f9_e728, 0x038a_a37c, 0x03ff_7512, 0x0bec_9d0c, 0x0ff1_d707, 0x10db_4714, 0x1454_4470, 0x19c2_5032, 0x1ca1_09c3, 0x236a_ea60,
            0x2593_1df4, 0x29a9_2821, 0x37bd_1cac, 0x3da6_6ca2, 0x3e6c_15d6, 0x401a_a6e3, 0x4034_57a2, 0x44cd_c064, 0x454d_aced, 0x532a_4594,
            0x5340_12c7, 0x5c39_8b98, 0x5e77_603c, 0x6a01_a3f8, 0x72c8_3830, 0x76dc_7729, 0x7788_59ce, 0x7bf8_e200, 0x8158_f13d, 0x81ba_8d7b,
            0x8304_41f3, 0x8e80_0746, 0x96dc_8cff, 0x9a07_0fce, 0x9a20_772d, 0x9edd_da1c, 0xa6fb_b11a, 0xab69_479f, 0xabdc_539c, 0xadb2_06b7,
            0xaeaa_f5b3, 0xb224_b41c, 0xb233_fc57, 0xb2d1_cedf, 0xb323_aee6, 0xb488_fed9, 0xbca6_960d, 0xc017_7e17, 0xc1f0_78d6, 0xc441_e20c,
            0xc59e_f8f3, 0xd164_02d4, 0xd39e_a025, 0xd495_c9cc, 0xd4db_d4fb, 0xdc8c_5595, 0xdd6b_31c0, 0xdfff_a234, 0xe204_002a, 0xef25_13c3,
            0xf162_2e88, 0xf217_16c8, 0xf761_53aa, 0xf846_7e9f, 0xf9c4_9714, 0xfdc4_8c88,
        ],
        shared: &[
            0x10db_4714, 0x72c8_3830, 0x9a20_772d, 0xadb2_06b7, 0xdc8c_5595,
        ],
        style: &[
            (0x1454_4470, Part::Hair), (0x236a_ea60, Part::Makeup), (0x401a_a6e3, Part::Lipstick), (0x44cd_c064, Part::HairColor), (0x454d_aced, Part::Makeup),
            (0x6a01_a3f8, Part::Blush), (0x81ba_8d7b, Part::Lashes), (0x8e80_0746, Part::Brows), (0x9edd_da1c, Part::Lipstick), (0xab69_479f, Part::HairColor),
            (0xb224_b41c, Part::Makeup), (0xb2d1_cedf, Part::Hair), (0xc1f0_78d6, Part::Eyeshadow), (0xf162_2e88, Part::Lashes), (0xf9c4_9714, Part::Makeup),
        ],
        elsewhere: ["Рокси", "ロキシー", "록시", "羅克西", "柔茜"],
        picture: 0x4299_3e67_b094_4ae1,
        other_picture: 0,
        shorts: &["Rox"],
        by_short: &[0x1860_fce0, 0x3814_b766, 0x3a71_f347, 0x4832_53ef, 0x6dd4_4ba8, 0x74eb_e060, 0x9053_10a5, 0x9056_109f, 0xa23c_b46c, 0xb13c_ccfc, 0xb5ea_dbc8, 0xd856_5bd6, 0xfa4c_f872],
        named: &[
            0x07fe_4103, 0x1860_fce0, 0x2f8c_1472, 0x3814_b766, 0x3a71_f347, 0x3f62_6802, 0x4832_53ef, 0x4856_cd11, 0x6165_1286, 0x6289_7b40,
            0x67fb_3dd3, 0x6dd4_4ba8, 0x6f66_e230, 0x7150_0633, 0x732a_f5a4, 0x74eb_e060, 0x77c4_406d, 0x805d_6920, 0x8065_b448, 0x9053_10a5,
            0x9056_109f, 0x9546_c985, 0x961c_d10f, 0xa23c_b46c, 0xa591_4d64, 0xaa3a_eb49, 0xaaa6_c810, 0xab77_83d5, 0xb13c_ccfc, 0xb527_dd47,
            0xb5c5_cf3b, 0xb5ea_dbc8, 0xbdb7_b04d, 0xc051_158e, 0xc3cc_46d3, 0xc63e_3ad1, 0xd3a4_960f, 0xef1b_ed37, 0xf744_8039, 0xf779_8132,
            0xfa4c_f872, 0xfca5_b885,
        ],
    },
    Person {
        id: "baeluxe",
        name: "Bae-Luxe",
        key: 0x83b2_f7d6_6155_d398,
        own: &[
            0x029a_864c, 0x0326_6a09, 0x064f_1be6, 0x0a47_80c5, 0x1036_32d5, 0x1060_aa2d, 0x19c2_5032, 0x1a14_a925, 0x1b66_8b9c, 0x1d70_a417,
            0x1eb1_d72e, 0x26a6_6fa0, 0x2735_6b9f, 0x28f2_d850, 0x2d02_bc5c, 0x3015_8a0e, 0x301c_b368, 0x33b7_76b6, 0x37bd_1cac, 0x3b65_629c,
            0x3fb1_79c9, 0x44d5_5285, 0x45aa_3c2d, 0x4d09_43f5, 0x521e_d5d2, 0x530f_a87a, 0x5595_332d, 0x55d4_5e0a, 0x55e7_55a9, 0x59ba_7f9e,
            0x614a_7a97, 0x6323_2aad, 0x6a01_a3f8, 0x6ff6_823f, 0x7051_558d, 0x7160_2c43, 0x72c8_3830, 0x776b_20b8, 0x78db_dd55, 0x809a_989f,
            0x81ba_8d7b, 0x84e7_9dec, 0x8d32_00df, 0x8fd9_96fd, 0x8ff8_40d6, 0x9083_1591, 0x917f_47d3, 0x9187_134f, 0x9a07_0fce, 0x9a20_772d,
            0x9a63_9d36, 0xa1aa_3842, 0xa6b6_5bde, 0xa6fb_b11a, 0xa889_4600, 0xa8b8_08bc, 0xa99a_ca7f, 0xadb2_06b7, 0xb488_fed9, 0xb58b_33b9,
            0xb62d_163b, 0xb73c_e367, 0xbebc_752e, 0xcca9_38c6, 0xcef8_4f6f, 0xd164_02d4, 0xd2f0_c8dc, 0xd909_4157, 0xdc8c_5595, 0xe064_abca,
            0xe0ca_00f5, 0xe180_d739, 0xe763_a3a8, 0xe9b2_191d, 0xeb10_ff11, 0xec95_3a4a, 0xed03_0e9a, 0xf2c2_6caf, 0xf63c_6e35, 0xfd18_f17a,
            0xfd4d_593d,
        ],
        shared: &[
            0x72c8_3830, 0x776b_20b8, 0x9a20_772d, 0x9a63_9d36, 0xadb2_06b7, 0xd2f0_c8dc, 0xdc8c_5595, 0xed03_0e9a,
        ],
        style: &[
            (0x064f_1be6, Part::Lipstick), (0x1a14_a925, Part::Lipstick), (0x26a6_6fa0, Part::Lipstick), (0x3015_8a0e, Part::Lipstick), (0x33b7_76b6, Part::Lipstick),
            (0x3b65_629c, Part::Hair), (0x4d09_43f5, Part::Lipstick), (0x521e_d5d2, Part::Makeup), (0x59ba_7f9e, Part::Brows), (0x6a01_a3f8, Part::Blush),
            (0x6ff6_823f, Part::Lipstick), (0x7051_558d, Part::Lipstick), (0x7160_2c43, Part::Hair), (0x81ba_8d7b, Part::Lashes), (0x8fd9_96fd, Part::Lipstick),
            (0x8ff8_40d6, Part::Lipstick), (0x9083_1591, Part::Lashes), (0xa1aa_3842, Part::Lipstick), (0xa6b6_5bde, Part::Lipstick), (0xa889_4600, Part::Lipstick),
            (0xa8b8_08bc, Part::Hair), (0xa99a_ca7f, Part::Lipstick), (0xb62d_163b, Part::Lipstick), (0xb73c_e367, Part::Lipstick), (0xcca9_38c6, Part::Hair),
            (0xd909_4157, Part::Lipstick), (0xe064_abca, Part::HairColor), (0xe763_a3a8, Part::HairColor), (0xeb10_ff11, Part::Lipstick), (0xfd18_f17a, Part::Lipstick),
        ],
        elsewhere: ["Бэйлюкс", "ベイラックス", "베이럭스", "貝樂克絲", "贝拉克斯"],
        picture: 0x199c_0ad1_0143_a49d,
        other_picture: 0,
        shorts: &["Luxe"],
        by_short: &[0x3044_8be9, 0x8271_f4ec],
        named: &[
            0x1411_72e1, 0x14b7_9c23, 0x2c29_9d25, 0x3044_8be9, 0x4c66_9b58, 0x6576_1b58, 0x6e44_583a, 0x7c90_aae3, 0x8271_f4ec, 0x8bdf_3d6c,
            0x9546_c985, 0x9b77_5a81, 0xc051_158e, 0xc4c8_6d40, 0xca14_0ad5, 0xde7b_7274, 0xe45d_49b8, 0xec4f_11ed, 0xf1df_0e3a,
        ],
    },
    Person {
        id: "selina",
        name: "Selina",
        key: 0x138d_0fad_85de_3de1,
        own: &[
            0x06be_d6f8, 0x0a2d_00a2, 0x1704_54a3, 0x3319_624a, 0x36fa_d0fe, 0x3866_7aa0, 0x6675_a3a8, 0x6e02_125c, 0x70da_e552, 0x72c8_3830,
            0x800b_b66f, 0x81ba_8d7b, 0x838a_2ab4, 0x8cd1_cf15, 0x9a20_772d, 0x9b3c_1601, 0xadb2_06b7, 0xb6eb_5ca8, 0xbc93_2e98, 0xc132_81a0,
            0xc132_b33b, 0xd2d2_5bfb, 0xde24_6f27, 0xe476_ff44, 0xed03_0e9a, 0xf723_ae94,
        ],
        shared: &[
            0x06be_d6f8, 0x6675_a3a8, 0x70da_e552, 0x72c8_3830, 0x9a20_772d, 0xadb2_06b7, 0xed03_0e9a,
        ],
        style: &[
            (0x3866_7aa0, Part::HairColor), (0x6e02_125c, Part::Makeup), (0x800b_b66f, Part::Makeup), (0x81ba_8d7b, Part::Lashes), (0x838a_2ab4, Part::Hair),
            (0x9b3c_1601, Part::Hair), (0xd2d2_5bfb, Part::Makeup), (0xde24_6f27, Part::Makeup), (0xe476_ff44, Part::Makeup),
        ],
        elsewhere: ["Селина", "セリーナ", "셀리나", "瑟琳娜", "塞琳娜"],
        picture: 0x1c90_20f3_b258_bc94,
        other_picture: 0,
        shorts: &[],
        by_short: &[],
        named: &[
            0x0752_b6ae, 0x482a_2e62, 0xb184_bb33, 0xfad5_7fc2,
        ],
    },
];

impl Person {
    /// Their name in the language Lucia's is in.
    pub fn called(&self, lucia: &str) -> &'static str {
        LUCIA_ELSEWHERE.iter().position(|l| *l == lucia).map_or(self.name, |i| self.elsewhere[i])
    }
}

pub fn of(key: u64) -> Option<&'static Person> {
    ALL.iter().find(|p| p.key == key)
}
