import React, { lazy, Suspense } from "react";
import { getCurrentWindow } from "@tauri-apps/api/window";
import ReactDOM from "react-dom/client";
import App from "./App";
import "./App.css";
import { HashRouter } from "react-router-dom";
import { GlobalDialog } from "./components/GlobalDialog";
import { GlobalLoading } from "./components/GlobalLoading";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { AppUpdateManager } from "./features/AppUpdateManager";

// Popup cạnh icon khay chạy trong cửa sổ riêng, không dùng router của cửa sổ chính.
const TrayPopup = lazy(() => import("./pages/TrayPopup"));
const isPopup = getCurrentWindow().label === "popup";

const queryClient = new QueryClient({
  defaultOptions: {
    queries: {
      retry: 1,
      staleTime: 1000 * 60 * 5,
      refetchOnWindowFocus: false,
    },
    mutations: {
      retry: 0,
    },
  },
});

ReactDOM.createRoot(document.getElementById("root") as HTMLElement).render(
  <React.StrictMode>
    <HashRouter>
      <QueryClientProvider client={queryClient}>
        {isPopup ? (
          <Suspense fallback={null}>
            <TrayPopup />
          </Suspense>
        ) : (
          <>
            <GlobalLoading />
            <GlobalDialog />
            {/* <AppUpdateManager /> */}
            <App />
          </>
        )}
      </QueryClientProvider>
    </HashRouter>
  </React.StrictMode>,
);
