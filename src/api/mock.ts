// Implémentation mock (navigateur / tests E2E). À compléter : ~40 messages fictifs réalistes,
// recherche simplifiée (filtrage texte + from:/subject:/has:attachment), progression simulée.

import type { Api } from "./index";

export const mockApi: Api = {
  openMailbox: async () => {
    throw new Error("mock non implémenté");
  },
  listMailboxes: async () => [],
  removeMailbox: async () => {},
  reindexMailbox: async () => {
    throw new Error("mock non implémenté");
  },
  cancelIndexing: async () => {},
  search: async () => ({ total: 0, items: [], highlight_terms: [], warnings: [], took_ms: 0 }),
  getMessage: async () => {
    throw new Error("mock non implémenté");
  },
  getRawMessage: async () => "",
  saveAttachment: async () => {},
  openAttachment: async () => {},
  suggestSenders: async () => [],
  pickMboxFiles: async () => [],
  pickSavePath: async () => null,
  onIndexingProgress: async () => () => {},
  onMailboxUpdated: async () => () => {},
  onOpenFiles: async () => () => {},
  onDropFiles: async () => () => {},
};
