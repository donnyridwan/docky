import React from "react";
import ReactDOM from "react-dom/client";
import "./styles/base.css";
import { ClipboardWindow } from "./clipboard/Clipboard";

ReactDOM.createRoot(document.getElementById("root")!).render(
  <React.StrictMode>
    <ClipboardWindow />
  </React.StrictMode>,
);
