<script setup lang="ts">
import { ref } from 'vue';

interface Field {
    key: string;
    label: string;
    value: string;
    restart: boolean;
}

const props = defineProps<{ fields: Field[] }>();

const values = ref<Record<string, string>>(
    Object.fromEntries(props.fields.map((field) => [field.key, field.value])),
);
const notice = ref('');
const restartRequired = ref<string[]>([]);

function isSecret(key: string): boolean {
    return key.includes('TOKEN') || key.includes('PASSWORD') || key.includes('SECRET');
}

async function save(): Promise<void> {
    const response = await fetch('/api/settings', {
        method: 'PUT',
        headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify(values.value),
    });
    const data = (await response.json()) as { ok: boolean; restart_required: string[] };
    restartRequired.value = data.restart_required ?? [];
    notice.value = data.ok
        ? '已保存。主人 ID 已热更新；其余带 * 的项需要重启后生效。'
        : '保存失败';
}

async function restart(): Promise<void> {
    await fetch('/api/restart', { method: 'POST' });
    notice.value = '正在重启，稍后刷新页面…';
}
</script>

<template>
    <main class="mx-auto max-w-4xl px-6 py-10">
        <header class="flex items-end justify-between">
            <div>
                <h1 class="text-2xl font-semibold text-zinc-900">设置</h1>
                <p class="mt-1 text-sm text-zinc-500">修改 .env；插件配置请在插件页编辑（保存后自动重载）</p>
            </div>
            <div class="flex gap-4 text-sm">
                <a class="text-zinc-600 underline" href="/plugins">插件</a>
                <a class="text-zinc-600 underline" href="/">返回</a>
            </div>
        </header>

        <p v-if="notice" class="mt-4 rounded-lg bg-emerald-50 px-4 py-2 text-sm text-emerald-700">{{ notice }}</p>

        <section class="mt-6 grid gap-4 rounded-xl border border-zinc-200 p-6">
            <label v-for="field in fields" :key="field.key" class="grid gap-1">
                <span class="text-sm font-medium text-zinc-800">
                    {{ field.label }}
                    <span v-if="field.key" class="ml-1 font-mono text-xs text-zinc-400">{{ field.key }}</span>
                </span>
                <input
                    v-model="values[field.key]"
                    :type="isSecret(field.key) ? 'password' : 'text'"
                    class="rounded border border-zinc-300 px-3 py-2 text-sm"
                />
            </label>

            <p class="text-xs text-zinc-500">
                带 * 的项保存后需要重启；主人 ID 会立即热更新。
                认证留空表示不校验（本机自用）；填了用户名/密码或 Token 后 WebUI 和 API 都需要认证。
            </p>

            <div class="flex flex-wrap gap-3">
                <button class="rounded bg-zinc-900 px-4 py-2 text-sm text-white" @click="save">保存</button>
                <button class="rounded border border-zinc-300 px-4 py-2 text-sm" @click="restart">重启服务</button>
            </div>
        </section>
    </main>
</template>