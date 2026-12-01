import React from "react";
import ReactDOM from "react-dom/client";
import App from "./App";
import { getLang } from "./i18n";

document.documentElement.lang = getLang();

const root = document.getElementById("root");
if (root) {
  ReactDOM.createRoot(root).render(
    <React.StrictMode>
      <App />
    </React.StrictMode>,
  );
}
