/* SPDX-License-Identifier: BSD-3-Clause */
/* Compiled against the prepared source only. No real network interfaces. */
#include <assert.h>
#include "wpa_supplicant/wpa_supplicant.c"
#include "p2p/p2p_i.h"

static struct wpa_global global;
static struct wpa_supplicant owner, other;
static struct p2p_data p2p;
static struct p2p_config config;
static const u8 scan[] = { 2, 0, 0, 0, 0, 1 };
static const u8 station[] = { 2, 0, 0, 0, 0, 2 };
static const u8 multicast[] = { 1, 0, 0, 0, 0, 4 };
static const u8 zero[ETH_ALEN];

static void check(struct wpa_supplicant *iface, const u8 *addr,
                  const u8 *expected)
{
	os_memcpy(iface->own_addr, addr, ETH_ALEN);
	wpas_p2p_sync_shared_addr(iface);
	assert(ether_addr_equal(global.p2p_dev_addr, expected));
	assert(ether_addr_equal(config.dev_addr, expected));
	assert(ether_addr_equal(p2p.intended_addr, scan));
	assert(ether_addr_equal(iface->own_addr, addr));
}

int main(void)
{
	p2p.cfg = &config;
	owner.global = other.global = &global;
	global.p2p_init_wpa_s = &owner;
	os_memcpy(p2p.intended_addr, scan, ETH_ALEN);
	check(&owner, station, zero);
	global.p2p = &p2p;
	check(&owner, scan, scan);
	check(&owner, station, station);
	check(&owner, station, station);
	check(&other, scan, station);
	check(&owner, multicast, station);
	check(&owner, zero, station);
	owner.p2p_mgmt = 1;
	check(&owner, scan, station);
	owner.p2p_mgmt = 0;
	owner.drv_flags = WPA_DRIVER_FLAGS_P2P_DEDICATED_INTERFACE;
	check(&owner, scan, station);
	owner.drv_flags = 0;
	check(&owner, scan, scan);
	puts("P2P shared address ownership checks passed");
	return 0;
}
