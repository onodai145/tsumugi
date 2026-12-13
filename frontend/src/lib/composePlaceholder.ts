import { t } from "./i18n";

export const COMPOSE_PLACEHOLDER_BANDS = {
  midnight: [
    () => t("compose_placeholder_midnight_1"),
    () => t("compose_placeholder_midnight_2"),
    () => t("compose_placeholder_midnight_3"),
    () => t("compose_placeholder_midnight_4"),
    () => t("compose_placeholder_midnight_5"),
    () => t("compose_placeholder_midnight_6"),
    () => t("compose_placeholder_midnight_7"),
  ],
  earlyMorning: [
    () => t("compose_placeholder_early_morning_1"),
    () => t("compose_placeholder_early_morning_2"),
    () => t("compose_placeholder_early_morning_3"),
    () => t("compose_placeholder_early_morning_4"),
    () => t("compose_placeholder_early_morning_5"),
    () => t("compose_placeholder_early_morning_6"),
    () => t("compose_placeholder_early_morning_7"),
  ],
  morning: [
    () => t("compose_placeholder_morning_1"),
    () => t("compose_placeholder_morning_2"),
    () => t("compose_placeholder_morning_3"),
    () => t("compose_placeholder_morning_4"),
    () => t("compose_placeholder_morning_5"),
    () => t("compose_placeholder_morning_6"),
    () => t("compose_placeholder_morning_7"),
  ],
  noon: [
    () => t("compose_placeholder_noon_1"),
    () => t("compose_placeholder_noon_2"),
    () => t("compose_placeholder_noon_3"),
    () => t("compose_placeholder_noon_4"),
    () => t("compose_placeholder_noon_5"),
    () => t("compose_placeholder_noon_6"),
    () => t("compose_placeholder_noon_7"),
  ],
  evening: [
    () => t("compose_placeholder_evening_1"),
    () => t("compose_placeholder_evening_2"),
    () => t("compose_placeholder_evening_3"),
    () => t("compose_placeholder_evening_4"),
    () => t("compose_placeholder_evening_5"),
    () => t("compose_placeholder_evening_6"),
    () => t("compose_placeholder_evening_7"),
  ],
  night: [
    () => t("compose_placeholder_night_1"),
    () => t("compose_placeholder_night_2"),
    () => t("compose_placeholder_night_3"),
    () => t("compose_placeholder_night_4"),
    () => t("compose_placeholder_night_5"),
    () => t("compose_placeholder_night_6"),
    () => t("compose_placeholder_night_7"),
  ],
} as const satisfies Record<string, readonly (() => string)[]>;

function bandForHour(hour: number): keyof typeof COMPOSE_PLACEHOLDER_BANDS {
  if (hour < 4) return "midnight";
  if (hour < 7) return "earlyMorning";
  if (hour < 10) return "morning";
  if (hour < 17) return "noon";
  if (hour < 19) return "evening";
  return "night";
}

/** 文言は呼んだときの言語で返すので、呼び出し元は関数のまま持って表示するたびに呼ぶ。 */
export function pickComposePlaceholder(date: Date = new Date()): () => string {
  const phrases = COMPOSE_PLACEHOLDER_BANDS[bandForHour(date.getHours())];
  return phrases[Math.floor(Math.random() * phrases.length)];
}
