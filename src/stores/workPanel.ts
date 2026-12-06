import { defineStore } from "pinia";
import { ref } from "vue";
import { api } from "@/api/http";

export type WorkPanelTab = "files" | "review" | "terminal";

export interface FileEntry {
  name: string;
  path: string;
  isDir: boolean;
  size: number;
}

export interface FileContentResponse {
  path: string;
  absolutePath: string;
  language: string;
  isBinary: boolean;
  tooLarge: boolean;
  size: number;
  content: string;
}

export interface GitDiffFile {
  path: string;
  status: string;
  patch: string;
}

export interface GitDiffResponse {
  isGitRepo: boolean;
  branch: string;
  files: GitDiffFile[];
  fullDiff: string;
}

export const useWorkPanelStore = defineStore("workPanel", () => {
  const activeTab = ref<WorkPanelTab>("files");
  const dirCache = ref<Map<string, FileEntry[]>>(new Map());
  const flatFiles = ref<string[]>([]);
  const selectedFile = ref<FileContentResponse | null>(null);
  const loadingFile = ref(false);
  const gitDiff = ref<GitDiffResponse | null>(null);
  const loadingDiff = ref(false);

  function clearProjectCache() {
    dirCache.value = new Map();
    flatFiles.value = [];
    selectedFile.value = null;
    gitDiff.value = null;
  }

  async function loadDir(projectId: string, relPath = ".") {
    const entries = await api.get<FileEntry[]>(
      `/projects/${projectId}/files?path=${encodeURIComponent(relPath)}`
    );
    const next = new Map(dirCache.value);
    next.set(relPath, entries);
    dirCache.value = next;
    return entries;
  }

  async function loadFlatFiles(projectId: string) {
    flatFiles.value = await api.get<string[]>(`/projects/${projectId}/files-flat`);
  }

  async function openFile(projectId: string, relPath: string) {
    loadingFile.value = true;
    try {
      selectedFile.value = await api.get<FileContentResponse>(
        `/projects/${projectId}/file-content?path=${encodeURIComponent(relPath)}`
      );
    } finally {
      loadingFile.value = false;
    }
  }

  async function loadGitDiff(projectId: string) {
    loadingDiff.value = true;
    try {
      gitDiff.value = await api.get<GitDiffResponse>(
        `/projects/${projectId}/git/diff`
      );
    } finally {
      loadingDiff.value = false;
    }
  }

  return {
    activeTab,
    dirCache,
    flatFiles,
    selectedFile,
    loadingFile,
    gitDiff,
    loadingDiff,
    clearProjectCache,
    loadDir,
    loadFlatFiles,
    openFile,
    loadGitDiff,
  };
});
