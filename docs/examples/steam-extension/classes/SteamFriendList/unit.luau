function class.Constructed(self)
	self.Data.Friends = {}
end

function class.Refresh(self)
	local user = game:GetService("SteamService"):GetLocalUser()
	self.Data.Friends = if user then user:GetFriends() else {}
	self.Count = #self.Data.Friends
	self.Refreshed:Fire(self.Count)
	return self.Count
end

function class.Names(self)
	local names = {}
	for _, friend in self.Data.Friends do
		table.insert(names, friend.PersonaName)
	end
	return names
end
