import { getBackendBootstrap } from "./bootstrap";

export interface TerminalConnection {
  sendInput: (data: string) => void;
  resize: (cols: number, rows: number) => void;
  close: () => void;
}

export async function connectTerminalWs(options: {
  projectId?: string | null;
  cols: number;
  rows: number;
  onData: (chunk: string) => void;
  onClose?: () => void;
}): Promise<TerminalConnection> {
  const { baseUrl, token } = await getBackendBootstrap();
  const wsBase = baseUrl.replace(/^http/, "ws");
  const params = new URLSearchParams({
    token,
    cols: String(options.cols),
    rows: String(options.rows),
  });
  if (options.projectId) {
    params.set("projectId", options.projectId);
  }

  const ws = new WebSocket(`${wsBase}/api/v1/ws/terminal?${params.toString()}`);

  ws.onmessage = (ev) => {
    if (typeof ev.data === "string") {
      options.onData(ev.data);
    }
  };
  ws.onclose = () => {
    options.onClose?.();
  };

  return {
    sendInput(data: string) {
      if (ws.readyState === WebSocket.OPEN) {
        ws.send(JSON.stringify({ type: "input", data }));
      }
    },
    resize(cols: number, rows: number) {
      if (ws.readyState === WebSocket.OPEN) {
        ws.send(JSON.stringify({ type: "resize", cols, rows }));
      }
    },
    close() {
      if (ws.readyState === WebSocket.OPEN || ws.readyState === WebSocket.CONNECTING) {
        ws.close();
      }
    },
  };
}
