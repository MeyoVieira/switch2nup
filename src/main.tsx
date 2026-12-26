import React from "react";
import ReactDOM from "react-dom/client";
import { MotionConfig } from "motion/react";
import { Toaster } from "sonner";
import App from "./App";
import "./index.css";

ReactDOM.createRoot(document.getElementById("root") as HTMLElement).render(
  <React.StrictMode>
    <MotionConfig reducedMotion="user">
      <App />
      <Toaster
        theme="light"
        richColors
        position="bottom-right"
        toastOptions={{
          className:
            "!bg-white !border !border-black/[0.06] !text-[#141416] !shadow-lg !rounded-2xl",
        }}
      />
    </MotionConfig>
  </React.StrictMode>,
);
