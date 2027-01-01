-- Kayitli uyelerin listesi (XEP-0133, get-registered-users-list).
-- Prosody'nin kendi yonetim komutlarinda bu yok. Yalniz yonetici calistirabilir.
local dataforms = require "prosody.util.dataforms";
local usermanager = require "prosody.core.usermanager";
local new_adhoc = module:require("adhoc").new;
local host = module.host;

module:depends("adhoc");

local result = dataforms.new {
	title = "Registered users";
	{ name = "FORM_TYPE", type = "hidden", value = "http://jabber.org/protocol/admin" };
	{ name = "registereduserjids", type = "text-multi", label = "Users" };
};

module:provides("adhoc", new_adhoc("Get List of Registered Users",
	"http://jabber.org/protocol/admin#get-registered-users-list",
	function ()
		local all = {};
		for name in usermanager.users(host) do
			all[#all + 1] = name .. "@" .. host;
		end
		table.sort(all);
		return {
			status = "completed";
			result = { layout = result, values = { registereduserjids = table.concat(all, "\n") } };
		};
	end, "admin"));
