//! The action names the panel posts to a node's control endpoint.
//!
//! Names are namespaced by the subsystem that owns the operation, matching the
//! node action server's dispatch table.

pub(crate) const NODE_INFO: &str = "node.info";
pub(crate) const NODE_STATS: &str = "node.stats";
pub(crate) const NODE_SYSTEM_INFO: &str = "node.system_info";
pub(crate) const NODE_ADDRESSES: &str = "node.addresses";
pub(crate) const NODE_DIAGNOSTICS: &str = "node.diagnostics";
pub(crate) const NODE_CONFIGURE: &str = "node.configure";
pub(crate) const NODE_STATUS: &str = "node.status";
pub(crate) const NODE_OPERATION: &str = "node.operation";
pub(crate) const NODE_DRAIN_ACTIVITY: &str = "node.drain_activity";

pub(crate) const INSTANCE_CREATE: &str = "instance.create";
pub(crate) const INSTANCE_DELETE: &str = "instance.delete";
pub(crate) const INSTANCE_POWER: &str = "instance.power";
pub(crate) const INSTANCE_STATS: &str = "instance.stats";
pub(crate) const INSTANCE_STATE: &str = "instance.state";
pub(crate) const INSTANCE_REBUILD: &str = "instance.rebuild";
pub(crate) const INSTANCE_CLONE: &str = "instance.clone";
pub(crate) const INSTANCE_RESCUE: &str = "instance.rescue";
pub(crate) const INSTANCE_DISABLE_RESCUE: &str = "instance.disable_rescue";
pub(crate) const INSTANCE_RESIZE: &str = "instance.resize";
pub(crate) const INSTANCE_MIGRATE: &str = "instance.migrate";
pub(crate) const INSTANCE_MIGRATE_DISK: &str = "instance.migrate_disk";
pub(crate) const INSTANCE_CANCEL_TRANSFER: &str = "instance.cancel_transfer";
pub(crate) const INSTANCE_SET_HOSTNAME: &str = "instance.set_hostname";
pub(crate) const INSTANCE_SET_ROOT_PASSWORD: &str = "instance.set_root_password";
pub(crate) const INSTANCE_UPDATE_CONFIG: &str = "instance.update_config";
pub(crate) const INSTANCE_RUN_INSTALL_SCRIPT: &str = "instance.run_install_script";
pub(crate) const INSTANCE_SET_SUSPENDED: &str = "instance.set_suspended";
pub(crate) const INSTANCE_INSTALL_LOGS: &str = "instance.install_logs";
pub(crate) const INSTANCE_EXEC: &str = "instance.exec";
pub(crate) const INSTANCE_EXPORT: &str = "instance.export";
pub(crate) const INSTANCE_IMPORT: &str = "instance.import";
pub(crate) const INSTANCE_OPEN_VNC: &str = "instance.open_vnc";
pub(crate) const INSTANCE_SET_VNC_PASSWORD: &str = "instance.set_vnc_password";
pub(crate) const INSTANCE_LIST_VNC_KEYMAPS: &str = "instance.list_vnc_keymaps";
pub(crate) const INSTANCE_LIST_PASSTHROUGH: &str = "instance.list_passthrough_devices";
pub(crate) const INSTANCE_ATTACH_PASSTHROUGH: &str = "instance.attach_passthrough_device";
pub(crate) const INSTANCE_DETACH_PASSTHROUGH: &str = "instance.detach_passthrough_device";
pub(crate) const INSTANCE_CONSOLE_TICKET: &str = "instance.console_ticket";
pub(crate) const INSTANCE_FILE_TICKET: &str = "instance.file_ticket";

pub(crate) const INSTANCE_LIST_FILES: &str = "instance.list_files";
pub(crate) const INSTANCE_SEARCH_FILES: &str = "instance.search_files";
pub(crate) const INSTANCE_READ_FILE: &str = "instance.read_file";
pub(crate) const INSTANCE_WRITE_FILE: &str = "instance.write_file";
pub(crate) const INSTANCE_CREATE_DIRECTORY: &str = "instance.create_directory";
pub(crate) const INSTANCE_RENAME_FILE: &str = "instance.rename_file";
pub(crate) const INSTANCE_COPY_FILE: &str = "instance.copy_file";
pub(crate) const INSTANCE_DELETE_FILES: &str = "instance.delete_files";
pub(crate) const INSTANCE_CHMOD_FILE: &str = "instance.chmod_file";
pub(crate) const INSTANCE_COMPRESS_FILES: &str = "instance.compress_files";
pub(crate) const INSTANCE_DECOMPRESS_FILE: &str = "instance.decompress_file";
pub(crate) const INSTANCE_PULL_FILE: &str = "instance.pull_file";
pub(crate) const INSTANCE_DOWNLOAD_FILE: &str = "instance.download_file";
pub(crate) const INSTANCE_UPLOAD_FILE: &str = "instance.upload_file";
pub(crate) const INSTANCE_CREATE_BACKUP: &str = "instance.create_backup";
pub(crate) const INSTANCE_DELETE_BACKUP: &str = "instance.delete_backup";
pub(crate) const INSTANCE_RESTORE_BACKUP: &str = "instance.restore_backup";
pub(crate) const INSTANCE_DOWNLOAD_BACKUP: &str = "instance.download_backup";

pub(crate) const FIREWALL_APPLY: &str = "firewall.apply";
pub(crate) const FIREWALL_REMOVE: &str = "firewall.remove";
pub(crate) const FIREWALL_BANDWIDTH_USAGE: &str = "firewall.bandwidth_usage";
pub(crate) const FIREWALL_APPLY_SPEED_CAPS: &str = "firewall.apply_speed_caps";
pub(crate) const FIREWALL_CONFIGURE_VPC_SUBNET: &str = "firewall.configure_vpc_subnet";
pub(crate) const FIREWALL_CONFIGURE_VPC_TUNNEL: &str = "firewall.configure_vpc_tunnel";
pub(crate) const FIREWALL_REBUILD_DHCP: &str = "firewall.rebuild_dhcp";

pub(crate) const MEDIA_LIST: &str = "media.list";
pub(crate) const MEDIA_OS_IMAGES: &str = "media.list_os_images";
pub(crate) const MEDIA_DELETE: &str = "media.delete";
pub(crate) const MEDIA_DOWNLOAD: &str = "media.download";
pub(crate) const MEDIA_CREATE_TEMPLATE: &str = "media.create_template";
pub(crate) const MEDIA_ATTACH_ISO: &str = "media.attach_iso";
pub(crate) const MEDIA_DETACH_ISO: &str = "media.detach_iso";

pub(crate) const INCUS_POOL_CREATE: &str = "incus.pool_create";
pub(crate) const INCUS_POOL_UPDATE: &str = "incus.pool_update";
pub(crate) const INCUS_POOL_DELETE: &str = "incus.pool_delete";
pub(crate) const INCUS_POOL_CONFIG: &str = "incus.pool_config";
pub(crate) const STORAGE_LIST_POOLS: &str = "storage.list_pools";
pub(crate) const STORAGE_CREATE_VOLUME: &str = "storage.create_volume";
pub(crate) const STORAGE_DELETE_VOLUME: &str = "storage.delete_volume";
pub(crate) const STORAGE_RESIZE_VOLUME: &str = "storage.resize_volume";
pub(crate) const STORAGE_RESIZE_DISK: &str = "storage.resize_disk";
pub(crate) const STORAGE_LIST_ORPHANED_DISKS: &str = "storage.list_orphaned_disks";
pub(crate) const STORAGE_REMOVE_ORPHANED_DISK: &str = "storage.remove_orphaned_disk";
pub(crate) const STORAGE_LIST_SMART: &str = "storage.list_smart";
pub(crate) const STORAGE_LIST_RAID: &str = "storage.list_raid";
