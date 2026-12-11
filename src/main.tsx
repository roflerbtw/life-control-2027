import { createRoot } from "react-dom/client";
import App from "./App";
import WindowChrome from "./WindowChrome";
import "./fonts.css";
import "./styles.css";
import "./help/help.css";
performance.mark("life-control:frontend-entry");
createRoot(document.getElementById("root")!).render(
  <>
    <WindowChrome />
    <App />
  </>,
);
