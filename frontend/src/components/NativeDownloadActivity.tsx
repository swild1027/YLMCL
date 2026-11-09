import {
  createContext,
  useContext,
  useLayoutEffect,
  type ReactNode,
} from "react";
import { Download } from "lucide-react";
import {
  installPhase,
  useNativeInstallActivity,
} from "../lib/nativeInstallActivity";
import {
  finishBoundPack,
  useNativeTransferActivity,
} from "../lib/nativeTransferActivity";
import ErrorBoundary from "./ErrorBoundary";

const InstallContext = createContext<
  ReturnType<typeof useNativeInstallActivity>
>(null!);

export function NativeInstallProvider({
  jobId,
  children,
}: {
  jobId: string;
  children: ReactNode;
}) {
  const job = useNativeInstallActivity(jobId);
  useLayoutEffect(() => finishBoundPack(jobId), [jobId]);
  return (
    <InstallContext.Provider value={job}>
      <ErrorBoundary>{children}</ErrorBoundary>
    </InstallContext.Provider>
  );
}

export function useInstallJob() {
  return useContext(InstallContext);
}

export function NativeDownloadIndicator({
  busy,
  onOpen,
}: {
  busy: boolean;
  onOpen: () => void;
}) {
  const { jobId, snapshot, error } = useInstallJob();
  const transfer = useNativeTransferActivity();
  if (
    !transfer &&
    !busy &&
    (!jobId || (snapshot && snapshot.state !== "running"))
  )
    return null;
  return (
    <button
      type="button"
      className="native-download-float page-enter"
      aria-label="查看下载任务"
      onClick={onOpen}
    >
      <Download size={19} aria-hidden="true" />
      <span>
        <strong>
          {transfer?.title ?? snapshot?.activity?.title ?? "下载任务"}
        </strong>
        <small>
          {transfer?.message ??
            (error ? "查看任务状态" : installPhase(snapshot))}
        </small>
      </span>
    </button>
  );
}
