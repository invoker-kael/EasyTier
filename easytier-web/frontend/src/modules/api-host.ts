interface ApiHost {
    value: string;
    usedAt: number;
}

const apiMeta = (window as any).apiMeta as { api_host?: string } | undefined;
const cleanUrl = (url: string) => url.trim().replace(/\/+$/, '');

const isValidHttpUrl = (value: string): boolean => {
    try {
        const url = new URL(value);
        return (url.protocol === "http:" || url.protocol === "https:") && Boolean(url.hostname);
    } catch {
        return false;
    }
};

const configuredApiHost = cleanUrl(apiMeta?.api_host ?? '');
const defaultApiHost = isValidHttpUrl(configuredApiHost)
    ? configuredApiHost
    : cleanUrl(location.origin + location.pathname);

const cleanAndLoadApiHosts = (): Array<ApiHost> => {
    try {
        const stored = localStorage.getItem('apiHosts');
        if (!stored) return [];

        const parsed: unknown = JSON.parse(stored);
        if (!Array.isArray(parsed)) return [];

        const hosts = parsed
            .filter((entry): entry is ApiHost => {
                if (typeof entry !== 'object' || entry === null) return false;
                const host = entry as Partial<ApiHost>;
                return typeof host.value === 'string'
                    && isValidHttpUrl(host.value)
                    && typeof host.usedAt === 'number';
            })
            .map(host => ({ value: cleanUrl(host.value), usedAt: host.usedAt }))
            .sort((a, b) => b.usedAt - a.usedAt)
            .slice(0, 10);

        localStorage.setItem('apiHosts', JSON.stringify(hosts));
        return hosts;
    } catch {
        return [];
    }
};

const saveApiHost = (host: string) => {
    const normalized = cleanUrl(host);
    if (!isValidHttpUrl(normalized)) return;

    const hosts = cleanAndLoadApiHosts().filter(item => item.value !== normalized);
    hosts.unshift({ value: normalized, usedAt: Date.now() });
    localStorage.setItem('apiHosts', JSON.stringify(hosts.slice(0, 10)));
};

const getInitialApiHost = (): string => cleanAndLoadApiHosts()[0]?.value ?? defaultApiHost;

const getApiBase = (): string => cleanAndLoadApiHosts()[0]?.value ?? defaultApiHost;

export { getInitialApiHost, cleanAndLoadApiHosts, saveApiHost, getApiBase };
