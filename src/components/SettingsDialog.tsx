// Settings panel: interface language (persisted through the API), the reading preferences, the
// optional local model for meaning search (local model) and the policy of the local MCP server.
// Opened by the gear button of the top bar or by the native menu (`open-settings` event).

import type { Language } from "../api";
import { systemLang, t, type MessageKey } from "../i18n";
import { useStore } from "../store";
import { CloseIcon } from "./Icons";
import { McpSection } from "./McpSection";
import { Modal } from "./Modal";
import { SemanticSection } from "./SemanticSection";
import "./SettingsDialog.css";

const LANG_NAME: Record<"en" | "fr", MessageKey> = { en: "settings.lang.en", fr: "settings.lang.fr" };

export function SettingsDialog() {
  const open = useStore((s) => s.settingsOpen);
  if (!open) return null;
  return <SettingsPanel />;
}

function SettingsPanel() {
  const setSettingsOpen = useStore((s) => s.setSettingsOpen);
  const close = () => setSettingsOpen(false);
  const language = useStore((s) => s.settings.language);
  const setLanguage = useStore((s) => s.setLanguage);
  const readerVisible = useStore((s) => s.readerVisible);
  const toggleReader = useStore((s) => s.toggleReader);
  const showRemoteImages = useStore((s) => s.showRemoteImages);
  const setShowRemoteImages = useStore((s) => s.setShowRemoteImages);
  // opened on the MCP section (dialog of the local model): that section takes the first focus
  const section = useStore((s) => s.settingsSection);

  const options: Array<{ value: Language; label: string }> = [
    { value: "system", label: t("settings.languageSystem", { language: t(LANG_NAME[systemLang()]) }) },
    { value: "en", label: t("settings.lang.en") },
    { value: "fr", label: t("settings.lang.fr") },
  ];

  return (
    <Modal
      title={t("settings.title")}
      onClose={close}
      testId="settings-dialog"
      className="settings"
      headerExtra={
        <button type="button" className="icon-btn" onClick={close} aria-label={t("settings.close")} title={t("settings.close")}>
          <CloseIcon />
        </button>
      }
    >
      <fieldset className="settings-group" role="radiogroup" aria-labelledby="settings-language" aria-describedby="settings-language-hint">
        <legend id="settings-language" className="settings-legend">
          {t("settings.language")}
        </legend>
        {options.map((o) => (
          <label key={o.value} className="settings-option">
            <input
              type="radio"
              name="settings-language"
              value={o.value}
              checked={language === o.value}
              onChange={() => void setLanguage(o.value)}
              data-autofocus={section === null && language === o.value ? "" : undefined}
            />
            <span lang={o.value === "system" ? undefined : o.value}>{o.label}</span>
          </label>
        ))}
        <p id="settings-language-hint" className="dlg-hint">
          {t("settings.languageHint")}
        </p>
      </fieldset>

      <fieldset className="settings-group">
        <legend className="settings-legend">{t("settings.reading")}</legend>
        <label className="settings-option">
          <input type="checkbox" checked={readerVisible} onChange={toggleReader} />
          <span>{t("settings.readerVisible")}</span>
        </label>
        <label className="settings-option">
          <input
            type="checkbox"
            checked={showRemoteImages}
            onChange={(e) => setShowRemoteImages(e.currentTarget.checked)}
            aria-describedby="settings-images-hint"
          />
          <span>{t("settings.remoteImages")}</span>
        </label>
        <p id="settings-images-hint" className="dlg-hint">
          {t("settings.remoteImagesHint")}
        </p>
      </fieldset>

      <SemanticSection />

      <McpSection initial={section === "mcp"} />
    </Modal>
  );
}
