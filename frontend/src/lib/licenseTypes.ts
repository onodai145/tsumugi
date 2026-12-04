// 第三者ライセンスの通知(dist/third-party-licenses.json)の形。ビルドのプラグインと画面で共有する(Issue #747)。
export type LicenseEcosystem = "app" | "rust" | "npm" | "android" | "other";

export interface LicenseComponent {
  ecosystem: LicenseEcosystem;
  name: string;
  /** 分からないものは空文字。 */
  version: string;
  license: string;
  /** `LicenseBundle.texts` の添字。 */
  texts: number[];
  authors?: string[];
  url?: string;
  /** MPL-2.0 の部品の、ソースの入手先。 */
  sourceUrl?: string;
}

export interface LicenseBundle {
  components: LicenseComponent[];
  texts: string[];
}
