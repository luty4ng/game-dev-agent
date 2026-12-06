import { getBackendBootstrap } from "./bootstrap";
import type { AgentStreamEvent } from "@/types/api";

export interface SseSubscription {
  close: () => void;
}

/**
 * Streams AgentStreamEvent frames from `GET /api/v1/runs/:runId/events` using fetch,
 * supporting Bearer authentication and `Last-Event-ID` replay on transient drops.
 */
export function subscribeRunSse(
  runId: string,
  onEvent: (event: AgentStreamEvent, eventId: string) => void,
  onError?: (err: Error) => void,
  initialLastEventId?: string
): SseSubscription {
  const controller = new AbortController();
  let lastEventId = initialLastEventId ?? "";
  let closed = false;

  async function pump() {
    const { baseUrl, token } = await getBackendBootstrap();
    let retries = 0;

    while (!closed && !controller.signal.aborted) {
      try {
        const headers: Record<string, string> = {
          Authorization: `Bearer ${token}`,
          Accept: "text/event-stream",
        };
        if (lastEventId) {
          headers["Last-Event-ID"] = lastEventId;
        }

        const resp = await fetch(
          `${baseUrl}/api/v1/runs/${encodeURIComponent(runId)}/events`,
          {
            method: "GET",
            headers,
            signal: controller.signal,
          }
        );

        if (!resp.ok || !resp.body) {
          throw new Error(`SSE HTTP ${resp.status}`);
        }

        retries = 0;
        const reader = resp.body.getReader();
        const decoder = new TextDecoder("utf-8");
        let buffer = "";
        let currentId = "";
        let dataLines: string[] = [];

        while (!closed) {
          const { done, value } = await reader.read();
          if (done) break;

          buffer += decoder.decode(value, { stream: true });
          const lines = buffer.split(/\r?\n/);
          buffer = lines.pop() ?? "";

          for (const line of lines) {
            if (line === "") {
              if (dataLines.length > 0) {
                const payload = dataLines.join("\n");
                if (currentId) lastEventId = currentId;
                try {
                  const parsed = JSON.parse(payload) as AgentStreamEvent;
                  onEvent(parsed, lastEventId);
                  if (parsed.type === "run_finished") {
                    closed = true;
                    return;
                  }
                } catch {
                  // Ignore malformed keepalive frames
                }
              }
              currentId = "";
              dataLines = [];
            } else if (line.startsWith("id:")) {
              currentId = line.slice(3).trim();
            } else if (line.startsWith("data:")) {
              dataLines.push(line.slice(5).trimStart());
            }
          }
        }
        return;
      } catch (err) {
        if (closed || controller.signal.aborted) return;
        retries += 1;
        if (retries > 4) {
          onError?.(err instanceof Error ? err : new Error(String(err)));
          return;
        }
        await new Promise((resolve) => setTimeout(resolve, 400 * retries));
      }
    }
  }

  void pump();

  return {
    close() {
      closed = true;
      controller.abort();
    },
  };
}
