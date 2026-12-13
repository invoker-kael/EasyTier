import { UUID } from './utils';
import { NetworkConfig, NetworkInstanceRunningInfo, VpnPortalInfo } from '../types/network';

export interface ValidateConfigResponse {
    toml_config: string;
}

export interface ListNetworkInstanceIdResponse {
    running_inst_ids: Array<UUID>,
    disabled_inst_ids: Array<UUID>,
}

export interface GenerateConfigResponse {
    toml_config?: string;
    error?: string;
}

export interface ParseConfigResponse {
    config?: NetworkConfig;
    error?: string;
}

export interface CollectNetworkInfoResponse {
    info: {
        map: Record<string, NetworkInstanceRunningInfo | undefined>;
    }
}

export namespace ConfigFilePermission {
    export type Flags = number;
    export const READ_ONLY: Flags = 1 << 0;
    export const NO_DELETE: Flags = 1 << 1;
    export function hasPermission(perm: Flags, flag: Flags): boolean {
        return (perm & flag) === flag;
    }
    export function isRemoveSaveable(perm: Flags): boolean {
        return !hasPermission(perm, NO_DELETE);
    }
    export function isEditable(perm: Flags): boolean {
        return !hasPermission(perm, READ_ONLY);
    }
    export function isDeletable(perm: Flags): boolean {
        return !hasPermission(perm, NO_DELETE);
    }
}

export interface NetworkMeta {
    network_name: string;
    config_permission: ConfigFilePermission.Flags;
}

export interface GetNetworkMetasResponse {
    metas: Record<string, NetworkMeta>;
}

export interface DerpMapApi {
    import_derp_map(source: string): Promise<string[]>;
}

export interface CredentialEntry {
    credential_id: string;
    expiry_unix: number | string;
    groups?: string[];
    allow_relay?: boolean;
    allowed_proxy_cidrs?: string[];
    reusable?: boolean;
}
export interface CredentialGrant {
    credential_id: string;
    groups: string[];
    allow_relay: boolean;
    allowed_proxy_cidrs: string[];
    reusable: boolean;
}
export interface CredentialCreated {
    credential_id: string;
    credential_secret: string;
    expiry_unix: number | string;
}
export type CredentialRequest =
    | { action: 'list' }
    | ({ action: 'generate'; ttl_seconds: number } & CredentialGrant)
    | ({ action: 'import'; credential_secret: string; expiry_unix: number } & CredentialGrant)
    | { action: 'revoke'; credential_id: string };
export interface CredentialResult {
    credentials?: CredentialEntry[];
    created?: CredentialCreated;
    success?: boolean;
}
export interface RemoteClient extends DerpMapApi {
    credential_manage?(inst_id: string, request: CredentialRequest): Promise<CredentialResult>;
    validate_config(config: NetworkConfig): Promise<ValidateConfigResponse>;
    run_network(config: NetworkConfig, save: boolean): Promise<undefined>;
    get_network_info(inst_id: string): Promise<NetworkInstanceRunningInfo | undefined>;
    get_vpn_portal_info(inst_id: string): Promise<VpnPortalInfo | undefined>;
    add_vpn_portal_client(inst_id: string, client: { name: string, virtual_ip: string, groups: string[] }): Promise<undefined>;
    remove_vpn_portal_client(inst_id: string, name: string): Promise<undefined>;
    clear_vpn_portal_clients(inst_id: string): Promise<undefined>;
    list_network_instance_ids(): Promise<ListNetworkInstanceIdResponse>;
    delete_network(inst_id: string): Promise<undefined>;
    update_network_instance_state(inst_id: string, disabled: boolean): Promise<undefined>;
    save_config(config: NetworkConfig): Promise<undefined>;
    get_network_config(inst_id: string): Promise<NetworkConfig>;
    generate_config(config: NetworkConfig): Promise<GenerateConfigResponse>;
    parse_config(toml_config: string): Promise<ParseConfigResponse>;
    get_network_metas(instance_ids: string[]): Promise<GetNetworkMetasResponse>;
}
