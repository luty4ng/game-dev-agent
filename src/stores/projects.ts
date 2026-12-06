import { defineStore } from "pinia";
import { computed, ref } from "vue";
import { api } from "@/api/http";
import type { EngineHint, Project } from "@/types/api";

export const useProjectsStore = defineStore("projects", () => {
  const projects = ref<Project[]>([]);
  const activeProjectId = ref<string | null>(null);
  const showArchived = ref(false);
  const loading = ref(false);

  const activeProject = computed(
    () => projects.value.find((p) => p.id === activeProjectId.value) ?? null
  );

  async function fetchProjects() {
    loading.value = true;
    try {
      projects.value = await api.get<Project[]>(
        `/projects?includeArchived=${showArchived.value}`
      );
    } finally {
      loading.value = false;
    }
  }

  async function addProject(rootPath: string, name?: string) {
    const proj = await api.post<Project>("/projects", { rootPath, name });
    const idx = projects.value.findIndex((p) => p.id === proj.id);
    if (idx !== -1) projects.value[idx] = proj;
    else projects.value.unshift(proj);
    activeProjectId.value = proj.id;
    return proj;
  }

  async function updateProject(
    id: string,
    patch: {
      name?: string;
      engineHint?: EngineHint;
      archived?: boolean;
      ignorePatterns?: string[];
    }
  ) {
    const updated = await api.patch<Project>(`/projects/${id}`, patch);
    const idx = projects.value.findIndex((p) => p.id === id);
    if (idx !== -1) projects.value[idx] = updated;
    if (updated.archived && !showArchived.value) {
      projects.value = projects.value.filter((p) => p.id !== id);
    }
    return updated;
  }

  async function deleteProject(id: string) {
    await api.delete(`/projects/${id}`);
    projects.value = projects.value.filter((p) => p.id !== id);
    if (activeProjectId.value === id) {
      activeProjectId.value = null;
    }
  }

  return {
    projects,
    activeProjectId,
    activeProject,
    showArchived,
    loading,
    fetchProjects,
    addProject,
    updateProject,
    deleteProject,
  };
});
