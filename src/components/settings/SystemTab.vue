<script setup lang="ts">
import { ref } from "vue";
import { Database, FolderOpen, Loader2, RefreshCw } from "lucide-vue-next";
import { useAppStore } from "@/stores/app";
import { useSettingsStore } from "@/stores/settings";
import { openInExplorerNative } from "@/api/bootstrap";
import ToggleSwitch from "@/components/common/ToggleSwitch.vue";

const appStore = useAppStore();
const settingsStore = useSettingsStore();

const redisUrl = ref(settingsStore.settings.redisUrl);
const redisEnabled = ref(settingsStore.settings.redisEnabled);
const testing = ref(false);

async function applyRedis() {
  testing.value = true;
  try {
    const result = await settingsStore.testRedis(
      redisUrl.value.trim(),
      redisEnabled.value,
      true
    );
    await appStore.refreshHealth();
    if (result.mode === "redis_connected") {
      appStore.showToast(`高速缓存服务已连接（${result.latencyMs} 毫秒）`, "success");
    } else {
      appStore.showToast(`已切换为内存降级模式：${result.reason}`, "info");
    }
  } finally {
    testing.value = false;
  }
}

async function openDataDir() {
  const dir = appStore.bootstrap?.dataDir;
  if (dir) {
    await openInExplorerNative(dir);
  }
}
</script>

<template>
  <div class="gda-settings-page">
    <div class="gda-settings-header">
      <div>
        <h2 class="gda-settings-title">系统与存储</h2>
        <p class="gda-settings-desc">
          本地数据库保存全部持久化会话与配置；外部高速缓存用于流式事件重放与并发锁，未启动时自动无感降级为内存模式。
        </p>
      </div>
    </div>

    <section class="gda-settings-section">
      <div class="gda-settings-section-title">高速缓存运行时</div>
      <div class="gda-settings-group">
        <div class="gda-settings-row">
          <div class="gda-settings-row-info">
            <div class="gda-settings-row-title flex items-center gap-2">
              <Database class="w-4 h-4 shrink-0" />
              <span>优先连接外部缓存服务</span>
            </div>
            <div class="gda-settings-row-sub">
              连接失败时不会中断应用，自动降级为内置内存事件流
            </div>
          </div>
          <div class="flex items-center gap-3 shrink-0">
            <span
              class="gda-badge tabular-nums"
              :style="{
                background:
                  appStore.health?.runtime.mode === 'redis_connected'
                    ? 'color-mix(in oklab, var(--ds-success) 16%, transparent)'
                    : 'color-mix(in oklab, var(--ds-warning) 16%, transparent)',
                color:
                  appStore.health?.runtime.mode === 'redis_connected'
                    ? 'var(--ds-success)'
                    : 'var(--ds-warning)',
              }"
            >
              <template v-if="appStore.health?.runtime.mode === 'redis_connected'">
                已连接 · {{ appStore.health.runtime.latencyMs }} 毫秒
              </template>
              <template v-else>内存降级模式</template>
            </span>
            <ToggleSwitch
              v-model="redisEnabled"
              aria-label="优先连接外部缓存服务"
            />
          </div>
        </div>

        <div class="p-4 space-y-2.5 border-t" style="border-color: var(--ds-border-default)">
          <label class="gda-label">缓存服务连接地址</label>
          <div class="flex items-center gap-2">
            <input
              v-model="redisUrl"
              class="gda-input font-mono flex-1"
              placeholder="redis://127.0.0.1:6379/0"
            />
            <button
              type="button"
              class="gda-btn gda-btn-primary"
              :disabled="testing"
              @click="applyRedis"
            >
              <Loader2 v-if="testing" class="w-3.5 h-3.5 animate-spin shrink-0" />
              <RefreshCw v-else class="w-3.5 h-3.5 shrink-0" />
              <span>测试并应用</span>
            </button>
          </div>
          <p
            v-if="appStore.health?.runtime.mode === 'memory_fallback'"
            class="text-xs font-mono m-0"
            style="color: var(--ds-text-muted)"
          >
            当前降级说明：{{ appStore.health.runtime.reason }}
          </p>
        </div>
      </div>
    </section>

    <section class="gda-settings-section">
      <div class="gda-settings-section-title">本地存储与运行信息</div>
      <div class="gda-settings-group">
        <div class="gda-settings-row">
          <div class="gda-settings-row-info">
            <div class="gda-settings-row-title">本地数据目录</div>
            <div class="gda-settings-row-sub font-mono truncate selectable">
              {{ appStore.bootstrap?.dataDir ?? "—" }}
            </div>
          </div>
          <button
            type="button"
            class="gda-btn gda-btn-secondary gda-btn-sm"
            @click="openDataDir"
          >
            <FolderOpen class="w-3.5 h-3.5 shrink-0" />
            <span>打开目录</span>
          </button>
        </div>

        <div class="gda-settings-row">
          <div class="gda-settings-row-title">本地数据库状态</div>
          <span
            class="gda-badge"
            style="
              background: color-mix(in oklab, var(--ds-success) 14%, transparent);
              color: var(--ds-success);
            "
          >
            {{ appStore.health?.sqlite === "ok" ? "正常 · 预写日志模式" : "状态未知" }}
          </span>
        </div>

        <div class="gda-settings-row">
          <div class="gda-settings-row-title">内嵌本地服务地址</div>
          <span
            class="text-xs font-mono selectable"
            style="color: var(--ds-text-secondary)"
          >
            {{ appStore.bootstrap?.baseUrl ?? "—" }}
          </span>
        </div>

        <div class="gda-settings-row">
          <div class="gda-settings-row-title">应用版本</div>
          <span
            class="text-xs font-mono tabular-nums"
            style="color: var(--ds-text-secondary)"
          >
            v{{ appStore.bootstrap?.appVersion ?? "0.1.0" }}
          </span>
        </div>
      </div>
    </section>
  </div>
</template>
