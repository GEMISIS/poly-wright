extends Node2D
## Hop main scene: instances level 1 on ready.

const LEVEL_1: PackedScene = preload("res://scenes/levels/level_1.tscn")

func _ready() -> void:
	var level: Node = LEVEL_1.instantiate()
	add_child(level)
