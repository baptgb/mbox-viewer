// Dialog of the optional local model for meaning search (local model, design section 10.1): the
// startup proposal, shown at most once per start by the store (`modelPromptOpen`), also opened by
// the Meaning button of the search bar while the model is not installed. It says what the model
// enables, the size of the one-time download and the network behaviour. Install starts the download
// (the only connection the app opens on its own) and the dialog then shows its progress with a
// Cancel button; it closes by itself when the model is installed. Not now postpones the proposal by
// 7 days, Never stores `never`, Escape or Close dismisses it for this start only (a running download
// goes on).

import { useEffect, useRef } from "react";
import type { ModelStatus } from "../api";
import { t } from "../i18n";
import { useStore } from "../store";
import { Modal } from "./Modal";
import {
  MODEL_ACTION_LABEL,
  ModelError,
  ModelFallbackNote,
  ModelProgress,
  isModelBusy,
  modelAction,
  modelFailure,
  modelSize,
  runModelAction,
} from "./ModelBits";

export function ModelPrompt() {
  const open = useStore((s) => s.modelPromptOpen);
  const status = useStore((s) => s.modelStatus);
  if (!open || !status) return null;
  return <ModelPromptDialog status={status} />;
}

function ModelPromptDialog({ status }: { status: ModelStatus }) {
  const answer = useStore((s) => s.answerModelPrompt);
  const installModel = useStore((s) => s.installModel);
  const reinstallModel = useStore((s) => s.reinstallModel);
  const cancel = useStore((s) => s.cancelModelInstall);
  const commandError = useStore((s) => s.modelError);
  const busy = isModelBusy(status);
  const failure = busy ? null : modelFailure(status, commandError);
  const action = modelAction(status, failure);
  const cancelRef = useRef<HTMLButtonElement>(null);
  const installRef = useRef<HTMLButtonElement>(null);

  // the button that had the focus disappears when the download starts or stops
  useEffect(() => {
    if (busy) cancelRef.current?.focus();
    else if (installRef.current && !installRef.current.contains(document.activeElement)) installRef.current.focus();
  }, [busy]);

  return (
    <Modal title={t("model.prompt.title")} onClose={() => void answer("close")} testId="model-prompt" className="model-prompt">
      <div className="model-prompt-text">
        <p data-testid="model-prompt-what">{t("model.prompt.body1")}</p>
        <p data-testid="model-prompt-size">{t("model.prompt.body2", { size: modelSize(status) })}</p>
        <p data-testid="model-prompt-privacy">{t("model.prompt.body3")}</p>
      </div>
      {busy && (
        <>
          <ModelProgress status={status} />
          <p className="dlg-hint">{t("model.prompt.background")}</p>
        </>
      )}
      {failure && <ModelError error={failure} />}
      {!busy && action === "fallback" && <ModelFallbackNote status={status} />}
      <div className="dlg-actions">
        {busy ? (
          <>
            <button type="button" className="btn" onClick={() => void answer("close")} data-testid="model-close">
              {t("model.prompt.close")}
            </button>
            <button ref={cancelRef} type="button" className="btn" onClick={() => void cancel()} data-testid="model-cancel">
              {t("model.cancel")}
            </button>
          </>
        ) : (
          <>
            <button type="button" className="btn btn-quiet" onClick={() => void answer("never")} data-testid="model-never">
              {t("model.prompt.never")}
            </button>
            <button type="button" className="btn" onClick={() => void answer("later")} data-testid="model-later">
              {t("model.prompt.later")}
            </button>
            <button
              ref={installRef}
              type="button"
              className="btn btn-primary"
              onClick={() => void runModelAction(action, { installModel, reinstallModel })}
              data-autofocus=""
              data-testid="model-install"
              data-action={action}
            >
              {t(MODEL_ACTION_LABEL[action])}
            </button>
          </>
        )}
      </div>
    </Modal>
  );
}
