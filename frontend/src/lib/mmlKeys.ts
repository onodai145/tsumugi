// MML の入力補助キー(Issue #500)。ソフトキーボードで切り替えが要る記号と、音符・長さをまとめて押せるようにする。
// insert はカーソル位置にそのまま入る文字。構文は検証しない(検証は Rust の parse_mml)。
import { t } from "./i18n";


export interface MmlKey {
  id: string;
  /// キーに出す文字
  label: string;
  /// 入る文字
  insert: string;
  /// 読み上げ名
  aria: () => string;
}

export interface MmlKeyGroup {
  id: string;
  /// グループの読み上げ名
  label: () => string;
  keys: readonly MmlKey[];
}

export const MML_KEY_GROUPS: readonly MmlKeyGroup[] = [
  {
    id: "notes",
    label: () => t("mml_group_notes"),
    keys: [
      { id: "c", label: "c", insert: "c", aria: () => t("mml_key_c") },
      { id: "d", label: "d", insert: "d", aria: () => t("mml_key_d") },
      { id: "e", label: "e", insert: "e", aria: () => t("mml_key_e") },
      { id: "f", label: "f", insert: "f", aria: () => t("mml_key_f") },
      { id: "g", label: "g", insert: "g", aria: () => t("mml_key_g") },
      { id: "a", label: "a", insert: "a", aria: () => t("mml_key_a") },
      { id: "b", label: "b", insert: "b", aria: () => t("mml_key_b") },
      { id: "r", label: "r", insert: "r", aria: () => t("mml_key_r") },
    ],
  },
  {
    id: "modifiers",
    label: () => t("mml_group_modifiers"),
    keys: [
      { id: "sharp", label: "#", insert: "#", aria: () => t("mml_key_sharp") },
      { id: "flat", label: "-", insert: "-", aria: () => t("mml_key_flat") },
      { id: "dot", label: ".", insert: ".", aria: () => t("mml_key_dot") },
      { id: "tie", label: "&", insert: "&", aria: () => t("mml_key_tie") },
      { id: "tie-len", label: "^", insert: "^", aria: () => t("mml_key_tie_len") },
    ],
  },
  {
    id: "octave",
    label: () => t("mml_group_octave"),
    keys: [
      { id: "oct-down", label: "<", insert: "<", aria: () => t("mml_key_oct_down") },
      { id: "oct-up", label: ">", insert: ">", aria: () => t("mml_key_oct_up") },
    ],
  },
  {
    id: "lengths",
    label: () => t("mml_group_lengths"),
    keys: ["1", "2", "4", "8", "16", "32"].map((n) => ({ id: `len-${n}`, label: n, insert: n, aria: () => t("mml_key_length", { length: n }) })),
  },
  {
    id: "params",
    label: () => t("mml_group_params"),
    keys: [
      { id: "param-y", label: "y", insert: "y", aria: () => t("mml_key_param_y") },
      { id: "param-m", label: "m", insert: "m", aria: () => t("mml_key_param_m") },
      { id: "param-k", label: "k", insert: "k", aria: () => t("mml_key_param_k") },
      { id: "param-p", label: "p", insert: "p", aria: () => t("mml_key_param_p") },
      { id: "param-x", label: "x", insert: "x", aria: () => t("mml_key_param_x") },
      { id: "param-z", label: "z", insert: "z", aria: () => t("mml_key_param_z") },
      { id: "param-comma", label: ",", insert: ",", aria: () => t("mml_key_param_comma") },
    ],
  },
  {
    id: "structure",
    label: () => t("mml_group_structure"),
    keys: [
      { id: "loop-open", label: "[", insert: "[", aria: () => t("mml_key_loop_open") },
      { id: "loop-close", label: "]", insert: "]", aria: () => t("mml_key_loop_close") },
      { id: "loop-escape", label: ":", insert: ":", aria: () => t("mml_key_loop_escape") },
      { id: "tuplet-open", label: "{", insert: "{", aria: () => t("mml_key_tuplet_open") },
      { id: "tuplet-close", label: "}", insert: "}", aria: () => t("mml_key_tuplet_close") },
      { id: "chord", label: "'", insert: "'", aria: () => t("mml_key_chord") },
      { id: "macro", label: "$", insert: "$", aria: () => t("mml_key_macro") },
      { id: "track", label: ";", insert: ";", aria: () => t("mml_key_track") },
    ],
  },
];
