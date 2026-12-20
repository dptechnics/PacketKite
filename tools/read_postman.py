"""Independent offline reader for the v2.1 subset emitted by the organization probe.

This exercises the Python JSON parser without sharing PacketKite's document
adapter. It does not claim full official JSON Schema coverage.
"""
import json
from pathlib import Path


def unique(pairs):
    fields = dict(pairs)
    if len(fields) != len(pairs):
        raise ValueError("Duplicate object key")
    return fields


def requests(items, prefix=()):
    assert isinstance(items, list)
    for item in items:
        assert isinstance(item["name"], str)
        path = prefix + (item["name"],)
        if "item" in item:
            assert "request" not in item
            yield from requests(item["item"], path)
            continue
        request = item["request"]
        assert isinstance(request["method"], str)
        assert isinstance(request["url"], str)
        for header in request.get("header", []):
            assert isinstance(header["key"], str)
            assert isinstance(header["value"], str)
            assert isinstance(header.get("disabled", False), bool)
        yield path, request["method"], request["url"]


def read_collection(path):
    doc = json.loads(path.read_bytes(), object_pairs_hook=unique)
    info = doc["info"]
    assert info["schema"] == "https://schema.getpostman.com/json/collection/v2.1.0/collection.json"
    assert info["name"] == "walter.v2"
    assert list(requests(doc["item"])) == [(("Status",), "GET", "http://127.0.0.1:18080/status")]
    return doc


if __name__ == "__main__":
    folder = Path(".local/m2a")
    original = read_collection(folder / "new.json")
    updated = read_collection(folder / "modified.json")
    assert updated["item"].pop() == {"name": "Devices", "item": []}
    assert original == updated
    print("Both generated v2.1 documents passed independent subset checks.")
