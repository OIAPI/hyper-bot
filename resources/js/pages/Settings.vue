<script setup lang="ts">
import { onMounted, ref } from 'vue';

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
const rawContent = ref('');
const rawNotice = ref('');
const restartRequired = ref<string[]>([]);

onMounted(async () => {
    const response = await fetch('/api/settings/raw');
    if (response.ok) {
        const data = (await response.json()) as { content: string };
        rawContent.value = data.content;
    }
});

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
        ? '已保存。认证/主人/日志/内存限制已热加载；目录、数据库等需要重启。'
        : '保存失败';
}

async function saveRaw(): Promise<void> {
    const response = await fetch('/api/settings/raw', {
        method: 'PUT',
        headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify({ content: rawContent.value }),
    });
    if (response.ok) {
        rawNotice.value = '已写入 .env，热加载项已立即生效；目录/数据库需重启。';
    } else {
        rawNotice.value = '保存失败';
    }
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
                <p class="mt-1 text-sm text-zinc-500">修改配置；认证/主人/日志/内存限制会自动热加载，目录/数据库等需要重启</p>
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
                认证 / 主人 ID / 日志轮转 / 插件内存限制会自动热加载；目录、数据库等需要重启。
                认证留空表示不校验（本机自用）；只填密码时任意用户名即可登录。
            </p>

            <div class="flex flex-wrap gap-3">
                <button class="rounded bg-zinc-900 px-4 py-2 text-sm text-white" @click="save">保存</button>
                <button class="rounded border border-zinc-300 px-4 py-2 text-sm" @click="restart">重启服务</button>
            </div>
        </section>

        <section class="mt-6 rounded-xl border border-zinc-200 p-6">
            <h2 class="text-lg font-semibold text-zinc-900">高级：直接编辑 .env</h2>
            <p class="mt-1 text-xs text-zinc-500">
                包含 APP_KEY、数据库、缓存等所有配置；保存后自动尝试热加载，目录/数据库需重启。留空不会覆盖。
            </p>
            <p v-if="rawNotice" class="mt-2 text-sm text-emerald-700">{{ rawNotice }}</p>
            <textarea
                v-model="rawContent"
                rows="18"
                class="mt-3 w-full rounded border border-zinc-300 p-3 font-mono text-xs"
                spellcheck="false"
            ></textarea>
            <button class="mt-3 rounded border border-zinc-300 px-4 py-2 text-sm" @click="saveRaw">保存 .env</button>
        </section>
    </main>
</template>