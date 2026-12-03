<script setup lang="ts">
import { ref } from 'vue';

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

interface SchemaField {
    type?: string;
    default?: unknown;
    description?: string;
}

interface Schema {
    properties?: Record<string, SchemaField>;
}

const props = defineProps<{ plugins: Plugin[] }>();

const rows = ref<Plugin[]>(props.plugins);
const editingId = ref('');
const schema = ref<Schema | null>(null);
const config = ref<Record<string, unknown>>({});
const configText = ref('');
const helpText = ref('');
const notice = ref('');

async function refresh(): Promise<void> {
    const response = await fetch('/api/plugins');
    const data = (await response.json()) as { items: Plugin[] };
    rows.value = data.items;
}

async function toggle(plugin: Plugin): Promise<void> {
    const action = plugin.enabled ? 'disable' : 'enable';
    await fetch(`/api/plugins/${encodeURIComponent(plugin.id)}/${action}`, { method: 'POST' });
    await refresh();
}

async function reload(plugin: Plugin): Promise<void> {
    await fetch(`/api/plugins/${encodeURIComponent(plugin.id)}/reload`, { method: 'POST' });
    await refresh();
}

async function openConfig(plugin: Plugin): Promise<void> {
    editingId.value = plugin.id;
    notice.value = '';
    helpText.value = '';

    const helpResponse = await fetch(`/api/plugins/${encodeURIComponent(plugin.id)}/help`);
    if (helpResponse.ok) {
        const helpData = (await helpResponse.json()) as { help: string | null };
        helpText.value = helpData.help ?? '';
    }

    const response = await fetch(`/api/plugins/${encodeURIComponent(plugin.id)}/config`);
    const data = (await response.json()) as { schema: Schema | null; config: Record<string, unknown> };
    schema.value = data.schema;
    config.value = { ...(data.config ?? {}) };
    configText.value = JSON.stringify(config.value, null, 2);

    const properties = data.schema?.properties ?? {};
    for (const [key, field] of Object.entries(properties)) {
        if (config.value[key] === undefined && field.default !== undefined) {
            config.value[key] = field.default;
        }
    }
}

async function saveJsonConfig(): Promise<void> {
    if (!editingId.value) return;

    let parsed: unknown;
    try {
        parsed = JSON.parse(configText.value || '{}');
    } catch (error) {
        notice.value = 'JSON 格式错误：' + String(error);
        return;
    }

    const response = await fetch(`/api/plugins/${encodeURIComponent(editingId.value)}/config`, {
        method: 'PUT',
        headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify(parsed),
    });

    if (response.ok) {
        notice.value = 'JSON 配置已保存，插件已重载';
        await refresh();
    } else {
        notice.value = '保存失败';
    }
}

async function saveConfig(): Promise<void> {
    if (!editingId.value) return;

    await fetch(`/api/plugins/${encodeURIComponent(editingId.value)}/config`, {
        method: 'PUT',
        headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify(config.value),
    });

    notice.value = '配置已保存，插件已重载';
    editingId.value = '';
    await refresh();
}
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

        <p v-if="notice" class="mt-4 rounded-lg bg-emerald-50 px-4 py-2 text-sm text-emerald-700">{{ notice }}</p>

        <div v-if="rows.length === 0" class="mt-10 rounded-xl border border-dashed border-zinc-300 p-10 text-center text-zinc-500">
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
                        <th class="px-4 py-3 text-right">操作</th>
                    </tr>
                </thead>
                <tbody class="divide-y divide-zinc-100">
                    <tr v-for="plugin in rows" :key="plugin.id">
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
                        <td class="px-4 py-3 text-right">
                            <div class="flex justify-end gap-2">
                                <button class="rounded border border-zinc-300 px-2 py-1 text-xs" @click="toggle(plugin)">
                                    {{ plugin.enabled ? '停用' : '启用' }}
                                </button>
                                <button class="rounded border border-zinc-300 px-2 py-1 text-xs" @click="reload(plugin)">重载</button>
                                <button class="rounded border border-zinc-300 px-2 py-1 text-xs" @click="openConfig(plugin)">配置</button>
                            </div>
                        </td>
                    </tr>
                </tbody>
            </table>
        </div>

        <section v-if="editingId" class="mt-6 rounded-xl border border-zinc-200 p-6">
            <div class="flex items-center justify-between">
                <h2 class="text-lg font-semibold text-zinc-900">配置 {{ editingId }}</h2>
                <button class="text-sm text-zinc-500 underline" @click="editingId = ''">关闭</button>
            </div>

            <pre v-if="helpText" class="mt-4 whitespace-pre-wrap rounded-lg bg-zinc-50 p-4 text-xs leading-5 text-zinc-700">{{ helpText }}</pre>

            <div class="mt-4">
                <p class="text-sm font-medium text-zinc-800">原始 JSON 配置</p>
                <p class="text-xs text-zinc-500">没有 schema 的插件（协议插件）在这里编辑；保存后自动重载。</p>
                <textarea
                    v-model="configText"
                    rows="10"
                    class="mt-2 w-full rounded border border-zinc-300 p-3 font-mono text-xs"
                    spellcheck="false"
                ></textarea>
                <button class="mt-2 rounded border border-zinc-300 px-4 py-2 text-sm" @click="saveJsonConfig">
                    保存 JSON
                </button>
            </div>

            <div v-if="schema?.properties && Object.keys(schema.properties).length" class="mt-4 grid gap-4">
                <label v-for="(field, key) in schema.properties" :key="key" class="grid gap-1">
                    <span class="text-sm font-medium text-zinc-800">{{ key }}</span>
                    <span v-if="field.description" class="text-xs text-zinc-500">{{ field.description }}</span>

                    <input
                        v-if="field.type === 'boolean'"
                        v-model="config[key]"
                        type="checkbox"
                        class="h-4 w-4"
                    />
                    <input
                        v-else-if="field.type === 'number' || field.type === 'integer'"
                        v-model.number="config[key]"
                        type="number"
                        class="rounded border border-zinc-300 px-3 py-2 text-sm"
                    />
                    <input
                        v-else
                        v-model="config[key]"
                        type="text"
                        class="rounded border border-zinc-300 px-3 py-2 text-sm"
                    />
                </label>
            </div>
            <p v-else class="mt-4 text-sm text-zinc-500">该插件没有声明配置 schema。</p>

            <div class="mt-4 flex gap-3">
                <button class="rounded bg-zinc-900 px-4 py-2 text-sm text-white" @click="saveConfig">保存并重载</button>
                <button class="rounded border border-zinc-300 px-4 py-2 text-sm" @click="editingId = ''">取消</button>
            </div>
        </section>
    </main>
</template>
