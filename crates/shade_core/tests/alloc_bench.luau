local K = Enum.Allocation
local N = 1000000

local function measure(name, write, read)
	local bestWrite, bestRead = math.huge, math.huge
	for _ = 1, 3 do
		local started = os.clock()
		write()
		local middle = os.clock()
		read()
		local finished = os.clock()
		bestWrite = math.min(bestWrite, middle - started)
		bestRead = math.min(bestRead, finished - middle)
	end
	print(string.format("%-34s write %7.2f ms %6.1f ns/op   read %7.2f ms %6.1f ns/op", name, bestWrite * 1000, bestWrite * 1e9 / N, bestRead * 1000, bestRead * 1e9 / N))
end

local list = table.create(N, 0)
measure("table (array)", function()
	for i = 1, N do
		list[i] = i
	end
end, function()
	local sum = 0
	for i = 1, N do
		sum += list[i]
	end
	return sum
end)

local raw = buffer.create(N * 8)
measure("buffer f64", function()
	for i = 1, N do
		buffer.writef64(raw, (i - 1) * 8, i)
	end
end, function()
	local sum = 0
	for i = 1, N do
		sum += buffer.readf64(raw, (i - 1) * 8)
	end
	return sum
end)

local numbers = Alloc(K.Number, N)
measure("Alloc Number", function()
	for i = 1, N do
		numbers[i] = i
	end
end, function()
	local sum = 0
	for i = 1, N do
		sum += numbers[i]
	end
	return sum
end)

local floats = Alloc(K.F32, N)
measure("Alloc F32", function()
	for i = 1, N do
		floats[i] = i
	end
end, function()
	local sum = 0
	for i = 1, N do
		sum += floats[i]
	end
	return sum
end)

local bytes = Alloc(K.U8, N)
measure("Alloc U8", function()
	for i = 1, N do
		bytes[i] = i % 256
	end
end, function()
	local sum = 0
	for i = 1, N do
		sum += bytes[i]
	end
	return sum
end)

measure("Alloc Number generalized for", function()
	for i = 1, N do
		numbers[i] = i
	end
end, function()
	local sum = 0
	for _, value in numbers do
		sum += value
	end
	return sum
end)

local plain = { Health = 0 }
measure("table record field", function()
	for i = 1, N do
		plain.Health = i
	end
end, function()
	local sum = 0
	for _ = 1, N do
		sum += plain.Health
	end
	return sum
end)

local record = Alloc({ Health = K.Number, Mana = K.Number, Stats = { Strength = K.U16, Agility = K.U16 } })
measure("Alloc record field", function()
	for i = 1, N do
		record.Health = i
	end
end, function()
	local sum = 0
	for _ = 1, N do
		sum += record.Health
	end
	return sum
end)

measure("Alloc nested record.Stats.Strength", function()
	for i = 1, N do
		record.Stats.Strength = i % 60000
	end
end, function()
	local sum = 0
	for _ = 1, N do
		sum += record.Stats.Strength
	end
	return sum
end)

local stats = record.Stats
measure("Alloc hoisted stats.Strength", function()
	for i = 1, N do
		stats.Strength = i % 60000
	end
end, function()
	local sum = 0
	for _ = 1, N do
		sum += stats.Strength
	end
	return sum
end)

local bones = Alloc({ Position = K.Vector3, Weight = K.F32 }, N)
measure("Alloc records bones[i].Weight", function()
	for i = 1, N do
		bones[i].Weight = i
	end
end, function()
	local sum = 0
	for i = 1, N do
		sum += bones[i].Weight
	end
	return sum
end)

local weights = bones.Weight
measure("Alloc column weights[i]", function()
	for i = 1, N do
		weights[i] = i
	end
end, function()
	local sum = 0
	for i = 1, N do
		sum += weights[i]
	end
	return sum
end)

local positions = Alloc(K.Vector3, N)
local unit = Vector3.new(1, 2, 3)
measure("Alloc Vector3 positions[i]", function()
	for i = 1, N do
		positions[i] = unit
	end
end, function()
	local sum = 0
	for i = 1, N do
		sum += positions[i].X
	end
	return sum
end)

local xs = positions.X
measure("Alloc Vector3 column xs[i]", function()
	for i = 1, N do
		xs[i] = i
	end
end, function()
	local sum = 0
	for i = 1, N do
		sum += xs[i]
	end
	return sum
end)

local vectors = table.create(N, unit)
measure("table of Vector3", function()
	for i = 1, N do
		vectors[i] = unit
	end
end, function()
	local sum = 0
	for i = 1, N do
		sum += vectors[i].X
	end
	return sum
end)

local function once(name, run)
	local best = math.huge
	for _ = 1, 3 do
		local started = os.clock()
		run()
		best = math.min(best, os.clock() - started)
	end
	print(string.format("%-34s %7.2f ms for %d elements (%5.2f ns each)", name, best * 1000, N, best * 1e9 / N))
end

local copyTarget = Alloc(K.Number, N)
local tableTarget = table.create(N, 0)
once("Alloc:Fill(1)", function()
	numbers:Fill(1)
end)
once("Alloc:CopyFrom(numbers)", function()
	copyTarget:CopyFrom(numbers)
end)
once("Luau loop copying a table", function()
	for i = 1, N do
		tableTarget[i] = list[i]
	end
end)
once("Alloc:Clone()", function()
	Dealloc(numbers:Clone())
end)
Dealloc(copyTarget)
Dealloc(numbers)
Dealloc(floats)
Dealloc(bytes)
Dealloc(bones)
Dealloc(positions)
print("bench done")
