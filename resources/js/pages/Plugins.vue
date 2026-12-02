<script setup lang="ts">
interface Plugin {
    id: string;
    name: string;
    version: string;
    kind: string;
    path: string;
    enabled: boolean;
    running: boolean;
    pid?: number | null;
    hooks: string[];
}

defineProps<{ plugins: Plugin[] }>();
</script>

<template>
    <main class="mx-auto max-w-6xl px-6 py-10">
        <header class="flex items-end justify-between">
            <div>
                <h1 class="text-2xl font-semibold text-zinc-900">插件</h1>
                <p class="mt-1 text-sm text-zinc-500">data/plugins 下的已安装插件</p>
            </div>
            <a class="text-sm text-zinc-600 underline" href="/">返回</a>
        </header>

        <div v-if="plugins.length === 0" class="mt-10 rounded-xl border border-dashed border-zinc-300 p-10 text-center text-zinc-500">
            还没有安装插件。使用 cargo run -- plugin:install &lt;git|dir|zip&gt; 安装。
        </div>

        <div v-else class="mt-6 overflow-hidden rounded-xl border border-zinc-200">
            <table class="w-full text-left text-sm">
                <thead class="bg-zinc-50 text-xs uppercase tracking-wide text-zinc-500">
                    <tr>
                        <th class="px-4 py-3">ID</th>
                        <th class="px-4 py-3">名称</th>
                        <th class="px-4 py-3">类型</th>
                        <th class="px-4 py-3">版本</th>
                        <th class="px-4 py-3">状态</th>
                        <th class="px-4 py-3">PID</th>
                    </tr>
                </thead>
                <tbody class="divide-y divide-zinc-100">
                    <tr v-for="plugin in plugins" :key="plugin.id">
                        <td class="px-4 py-3 font-mono text-xs">{{ plugin.id }}</td>
                        <td class="px-4 py-3">{{ plugin.name }}</td>
                        <td class="px-4 py-3">{{ plugin.kind }}</td>
                        <td class="px-4 py-3">{{ plugin.version || '-' }}</td>
                        <td class="px-4 py-3">
                            <span :class="plugin.running ? 'text-emerald-600' : 'text-zinc-400'">
                                {{ plugin.running ? '运行中' : (plugin.enabled ? '已启用' : '已停用') }}
                            </span>
                        </td>
                        <td class="px-4 py-3 font-mono text-xs">{{ plugin.pid ?? '-' }}</td>
                    </tr>
                </tbody>
            </table>
        </div>
    </main>
</template>
