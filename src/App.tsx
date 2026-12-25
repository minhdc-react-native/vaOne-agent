import { Routes, Route, useNavigate } from "react-router-dom";
import { lazy, Suspense, useEffect, useRef } from "react";
import { emit, listen } from "@tauri-apps/api/event";
import { BlankPage } from "./pages/BlankPage";
import {
  enable,
  isEnabled,
} from "@tauri-apps/plugin-autostart";
import { useAppStore } from "./stores/app.store";
import { restoreSupplierSession } from "./service/supplierLogin";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { invoke } from "@tauri-apps/api/core";

// Lúc khởi động chỉ cần route "/blank". Các page còn lại được lazy-load
// (tách chunk riêng) để bundle khởi động nhỏ, React mount nhanh và
// phát "main-ready" sớm hơn, nhờ đó splash đóng sớm hơn.
const SettingsPage = lazy(() => import("./pages/Settings"));
const Dashboard = lazy(() => import("./pages/Dashboard"));
const WebApps = lazy(() => import("./pages/WebApps"));
const SupplierSync = lazy(() => import("./pages/SupplierSync"));
const LoginPage = lazy(() => import("./pages/LoginPage"));
const QuitPage = lazy(() => import("./pages/QuitPage"));
const ProgressTask = lazy(() => import("./pages/ProgressTask"));
const GetInvoices = lazy(() =>
  import("./pages/GetInvoices").then(m => ({ default: m.GetInvoices })),
);
const PreviewReport = lazy(() =>
  import("./pages/PreviewReport").then(m => ({ default: m.PreviewReport })),
);
const UpdatePage = lazy(() =>
  import("./pages/Update").then(m => ({ default: m.UpdatePage })),
);
const TaxConfig = lazy(() =>
  import("./pages/TaxConfig").then(m => ({ default: m.TaxConfig })),
);
const TaxInvoiceManager = lazy(() =>
  import("./features/TaxInvoiceManager").then(m => ({ default: m.TaxInvoiceManager })),
);

function App() {
  const navigate = useNavigate();
  const setOpenOverlay = useAppStore(store => store.setOpenOverlay);
  const setSyncProgress = useAppStore(store => store.setSyncProgress);
  // Giữ navigate trong ref để không phải đăng ký lại listener mỗi lần đổi route
  const navigateRef = useRef(navigate);
  navigateRef.current = navigate;


  useEffect(() => {
    console.log("[REACT] App mounted");
    emit("main-ready").catch(console.error);
  }, []);

  useEffect(() => {
    let unlisteners: (() => void)[] = [];
    let disposed = false;

    const setupListeners = async () => {
      const listeners = await Promise.all([
        listen("tray-navigate", (event) => {
          const { route, data } = event.payload as {
            route: string;
            data: any;
          };

          navigateRef.current(route, { state: data });
        }),

        // Đăng xuất từ web.
        listen("supplier-logout", () => {
          useAppStore.getState().clearSupplier();
        }),

        listen("modal_closed", () => {
          setOpenOverlay(false);
        }),

        listen<{
          completed: number;
          total: number;
          item: any;
        }>("sync-progress", (event) => {
          setSyncProgress(event.payload);
        }),
      ]);

      // Effect đã cleanup trước khi listen xong thì hủy ngay
      if (disposed) {
        listeners.forEach(unlisten => unlisten());
        return;
      }
      unlisteners = listeners;
    };

    setupListeners();

    return () => {
      disposed = true;
      unlisteners.forEach(unlisten => unlisten());
    };
  }, [setOpenOverlay, setSyncProgress]);

  const restored = useRef(false);
  useEffect(() => {
    if (restored.current || getCurrentWindow().label !== "main") return;
    restored.current = true;
    void restoreSupplierSession();
  }, []);

  // useUpdater();
  const autostartInitialized = useAppStore(store => store.autostartInitialized);
  const setAutostartInitialized = useAppStore(store => store.setAutostartInitialized);
  useEffect(() => {
    if (autostartInitialized) return;

    (async () => {
      try {
        const enabled = await isEnabled();

        if (!enabled) {
          await enable();
        }

        setAutostartInitialized(true);
      } catch (err) {
        console.error("Failed to initialize autostart:", err);
      }
    })();
  }, [autostartInitialized, setAutostartInitialized]);

  const login = useAppStore(s => s.login);

  useEffect(() => {
    if (!login) return;
    invoke("connect_invoice", {
      login,
    });
  }, [login]);
  return (
    <>
      <StartupRedirect />

      <Suspense fallback={null}>
        <Routes>
          <Route path="/blank" element={<BlankPage />} />
          <Route path="/dashboard" element={<Dashboard />} />
          <Route path="/report" element={<PreviewReport />} />
          <Route path="/settings" element={<SettingsPage />} />
          <Route path="/tax-config/:taxCode?" element={<TaxConfig />} />
          <Route path="/history-invoice/:taxCode?" element={<TaxInvoiceManager />} />
          <Route path="/web-apps" element={<WebApps />} />
          <Route path="/supplier-sync" element={<SupplierSync />} />
          <Route path="/login" element={<LoginPage />} />
          <Route path="/get-invoices" element={<GetInvoices />} />
          <Route path="/progress-task" element={<ProgressTask />} />
          <Route path="/update" element={<UpdatePage />} />
          <Route path="/quit" element={<QuitPage />} />
        </Routes>
      </Suspense>
    </>
  );
}

export default App;

function StartupRedirect() {
  const navigate = useNavigate();

  useEffect(() => {
    navigate("/blank", { replace: true });
  }, []);

  return null;
}